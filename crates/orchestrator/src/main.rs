use anyhow::Result;
use elevator_orchestrator::connection::ElevatorHandle;
use elevator_orchestrator::parser::{FATStep, FATTest};
use elevator_orchestrator::trace::{self, OrchestratorEvent, TraceEntry};
use elevator_orchestrator::{SIMULATOR_IPS, connection::ElevatorConnection};
use elevator_protocol::{ElevatorCommand, ElevatorId, MotorDirection, OrderType};
use futures::future::{join_all, try_join_all};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::mpsc;

async fn spawn_test_executor(
    test: FATTest,
    trace_tx: mpsc::Sender<TraceEntry>,
    mut handles: HashMap<ElevatorId, ElevatorHandle>,
) -> Result<()> {
    trace_tx
        .send(OrchestratorEvent::Start(test.name).into())
        .await
        .unwrap();

    for setup_step in &test.setup {
        let connection = handles.get(&setup_step.elevator).unwrap();
        connection
            .command_tx
            .send(ElevatorCommand::PressButton {
                order: OrderType::Cab,
                floor: setup_step.target_floor,
                hold: false,
            })
            .await
            .unwrap();
    }

    // Wait for steady state
    let wait_handles = handles.iter_mut().map(|(&id, handle)| {
        let target_setup = test
            .setup
            .iter()
            .find(|&setup| setup.elevator == id)
            .unwrap();

        let target_floor = target_setup.target_floor;

        handle.wait_for_state(Duration::from_secs(10), move |state| {
            state.direction == MotorDirection::Stop
                && state.floor == Some(target_floor)
                && !state.door_light
        })
    });

    try_join_all(wait_handles)
        .await
        .expect("Timed out waiting for setup steady state");

    trace_tx
        .send(OrchestratorEvent::SetupComplete.into())
        .await
        .unwrap();

    for test_step in &test.steps {
        match test_step {
            FATStep::InjectOrder {
                order_type,
                elevator,
                floor,
            } => {
                let connection = handles.get(elevator).unwrap();
                connection
                    .command_tx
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
                            elevator_id: *elevator,
                            order: *order_type,
                            floor: *floor,
                        }
                        .into(),
                    )
                    .await
                    .unwrap();
            }
            FATStep::Wait { seconds } => {
                trace_tx.send(OrchestratorEvent::Wait.into()).await.unwrap();
                tokio::time::sleep(Duration::from_secs(*seconds)).await;
            }
            FATStep::WaitFor { timeout, until } => {
                //     match until {
                //     WaitCondition::AnyElevatorMoving => {
                //         let mut rx = trace_rx.resubscribe();
                //         // Wait for the first elevator to change its direction
                //         _ = rx
                //             .wait_for_observation(*timeout, move |obs| {
                //                 obs.state.direction != MotorDirection::Stop
                //             })
                //             .await;
                //     }
                //     WaitCondition::AllIdle => {
                //         // Wait for steady state
                //         // let steady_state_futures = test.setup.iter().map(|setup_step| {
                //         //     let mut rx = trace_rx.resubscribe();
                //         //     let elevator_id = setup_step.elevator as u8;
                //         //     let target_floor = setup_step.target_floor;

                //         //     async move {
                //         //         rx.wait_for_observation(Duration::from_secs(20), move |obs| {
                //         //             obs.elevator_id == elevator_id
                //         //                 && obs.state.direction == MotorDirection::Stop
                //         //                 && obs.state.floor == Some(target_floor)
                //         //                 && !obs.state.door_light
                //         //         })
                //         //         .await
                //         //     }
                //         // });

                //         // try_join_all(steady_state_futures)
                //         //     .await
                //         //     .expect("Timed out waiting for setup steady state");
                //     }
                //     WaitCondition::ElevatorMoving { elevator } => todo!(),
                //     WaitCondition::ElevatorAtFloor { elevator, floor } => todo!(),
                //     WaitCondition::DoorOpen { elevator, floor } => todo!(),
                //     WaitCondition::OrderLight {
                //         elevator,
                //         order_type,
                //         floor,
                //         on,
                //     } => todo!(),
                // }
            }
            FATStep::SetObstruction { elevator, active } => {
                let connection = handles.get(elevator).unwrap();
                connection
                    .command_tx
                    .send(ElevatorCommand::SetObstruction { active: *active })
                    .await
                    .unwrap();

                trace_tx
                    .send(OrchestratorEvent::ObstructionSet { active: *active }.into())
                    .await
                    .unwrap();
            }
            FATStep::SetMotor { elevator, enabled } => {
                let connection = handles.get(elevator).unwrap();
                connection
                    .command_tx
                    .send(ElevatorCommand::SetMotor { enabled: *enabled })
                    .await
                    .unwrap();

                trace_tx
                    .send(OrchestratorEvent::MotorSet { enabled: *enabled }.into())
                    .await
                    .unwrap();
            }
            FATStep::SetNetwork { .. } => eprintln!("Set network not implemented"),
            FATStep::SetStopButton { .. } => eprintln!("Set stop button not implemented"),
        }
    }

    trace_tx
        .send(OrchestratorEvent::TestComplete.into())
        .await
        .unwrap();

    Ok(())
}

#[tokio::main]
async fn main() {
    let test = FATTest::new("CAB-NORMAL.yml").expect("Could not read test file");
    let (trace_tx, trace_rx) = mpsc::channel::<TraceEntry>(100);

    let elevator_connections = try_join_all(
        SIMULATOR_IPS
            .iter()
            .enumerate()
            .map(|(id, &addr)| ElevatorConnection::new(id as u8, addr)),
    )
    .await
    .unwrap();

    let elevator_handles: HashMap<ElevatorId, ElevatorHandle> = join_all(
        elevator_connections
            .into_iter()
            .map(|c| c.spawn_actor(trace_tx.clone())),
    )
    .await
    .into_iter()
    .map(|h| (h.id, h))
    .collect();

    trace::trace_logger(trace_rx);

    _ = spawn_test_executor(test, trace_tx, elevator_handles).await;
}
