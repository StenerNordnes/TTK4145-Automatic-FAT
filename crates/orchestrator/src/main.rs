use anyhow::Result;
use elevator_orchestrator::parser::{FATStep, FATTest};
use elevator_orchestrator::trace::{self, OrchestratorEvent, RecieverExt, TraceEntry};
use elevator_orchestrator::{SIMULATOR_IPS, connection::ElevatorConnection};
use elevator_protocol::{ElevatorCommand, MotorDirection, OrderType};
use futures::future::try_join_all;
use std::net::SocketAddrV4;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;

fn spawn_test_executor(
    test: FATTest,
    command_txs: Vec<mpsc::Sender<ElevatorCommand>>,
    trace_tx: broadcast::Sender<TraceEntry>,
    trace_rx: broadcast::Receiver<TraceEntry>,
) -> JoinHandle<Result<()>> {
    tokio::spawn(async move {
        trace_tx.send(OrchestratorEvent::Start.into()).unwrap();

        for setup_step in &test.setup {
            let connection = command_txs.get(setup_step.elevator).unwrap();
            connection
                .send(ElevatorCommand::PressButton {
                    order: OrderType::Cab,
                    floor: setup_step.target_floor,
                    hold: false,
                })
                .await
                .unwrap();
        }

        // Wait for steady state
        let steady_state_futures = test.setup.iter().map(|setup_step| {
            let mut rx = trace_rx.resubscribe();
            let elevator_id = setup_step.elevator as u8;
            let target_floor = setup_step.target_floor;

            async move {
                rx.wait_for_state(elevator_id, Duration::from_secs(20), move |state| {
                    state.direction == MotorDirection::Stop
                        && state.floor == Some(target_floor)
                        && !state.door_light
                })
                .await
            }
        });

        try_join_all(steady_state_futures)
            .await
            .expect("Timed out waiting for setup steady state");

        trace_tx
            .send(OrchestratorEvent::SetupComplete.into())
            .unwrap();

        for test_step in &test.steps {
            match test_step {
                FATStep::InjectOrder {
                    order_type,
                    elevator,
                    floor,
                } => {
                    let connection = command_txs.get(*elevator).unwrap();
                    connection
                        .send(ElevatorCommand::PressButton {
                            floor: *floor,
                            order: *order_type,
                            hold: false,
                        })
                        .await
                        .unwrap();

                    trace_tx
                        .send(
                            OrchestratorEvent::OrderInjected {
                                elevator: *elevator,
                                order: *order_type,
                                floor: *floor,
                            }
                            .into(),
                        )
                        .unwrap();
                }
                FATStep::Wait { seconds } => {
                    trace_tx.send(OrchestratorEvent::Wait.into()).unwrap();
                    tokio::time::sleep(Duration::from_secs(*seconds)).await;
                }
                FATStep::WaitFor { .. } => eprintln!("Wait for not implemented"),
                FATStep::SetObstruction { elevator, active } => {
                    let connection = command_txs.get(*elevator).unwrap();
                    connection
                        .send(ElevatorCommand::SetObstruction { active: *active })
                        .await
                        .unwrap();

                    trace_tx
                        .send(OrchestratorEvent::ObstructionSet { active: *active }.into())
                        .unwrap();
                }
                FATStep::SetMotor { elevator, enabled } => {
                    let connection = command_txs.get(*elevator).unwrap();
                    connection
                        .send(ElevatorCommand::SetMotor { enabled: *enabled })
                        .await
                        .unwrap();

                    trace_tx
                        .send(OrchestratorEvent::MotorSet { enabled: *enabled }.into())
                        .unwrap();
                }
                FATStep::SetNetwork { .. } => eprintln!("Set network not implemented"),
                FATStep::SetStopButton { .. } => eprintln!("Set stop button not implemented"),
            }
        }

        trace_tx
            .send(OrchestratorEvent::TestComplete.into())
            .unwrap();

        Ok(())
    })
}

#[tokio::main]
async fn main() {
    let test = FATTest::new("CAB-NORMAL.yml").expect("Could not read test file");

    let simulator_ips = SIMULATOR_IPS
        .split(",")
        .map(|ip| ip.parse::<SocketAddrV4>().unwrap());

    let elevator_connections = try_join_all(
        simulator_ips
            .enumerate()
            .map(|(id, addr)| ElevatorConnection::new(id as u8, addr)),
    )
    .await
    .unwrap();

    let (trace_tx, trace_rx) = broadcast::channel::<TraceEntry>(100);

    let command_txs = elevator_connections
        .into_iter()
        .map(|c| c.spawn_actor(trace_tx.clone()))
        .collect();

    spawn_test_executor(test, command_txs, trace_tx, trace_rx.resubscribe());

    trace::trace_logger(trace_rx).await;
}
