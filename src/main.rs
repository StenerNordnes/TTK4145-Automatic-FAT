use anyhow::Result;
use elevator_orchestrator::CONFIG;
use elevator_orchestrator::connection::ElevatorConnection;
use elevator_orchestrator::connection::ElevatorHandle;
use elevator_orchestrator::network::ElevatorNetwork;
use elevator_orchestrator::parser::{FATStep, FATTest, WaitCondition};
use elevator_orchestrator::protocol::{ElevatorCommand, ElevatorId, MotorDirection, OrderType};
use elevator_orchestrator::trace::{self, OrchestratorEvent, TraceEntry};
use futures::StreamExt;
use futures::future::{join_all, try_join_all};
use futures::stream::FuturesUnordered;
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::mpsc;

async fn spawn_test_executor(
    test: FATTest,
    trace_tx: mpsc::Sender<TraceEntry>,
    mut handles: HashMap<ElevatorId, ElevatorHandle>,
) -> Result<()> {
    let network = ElevatorNetwork::new(CONFIG.compose_project.as_str()).await?;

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

        handle.wait_for_state(Duration::from_secs(30), move |state| {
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
                trace_tx
                    .send(OrchestratorEvent::WaitFor(until.clone()).into())
                    .await
                    .unwrap();

                match until {
                    WaitCondition::AnyElevatorMoving => {
                        let mut wait_handles: FuturesUnordered<_> = handles
                            .values_mut()
                            .map(|handle| {
                                handle.wait_for_state(*timeout, |state| {
                                    state.direction != MotorDirection::Stop
                                })
                            })
                            .collect();

                        // Wait only for the first future
                        let res = wait_handles.next().await.unwrap();
                        res.expect("Timed out waiting for AnyElevatorMoving");
                    }
                    WaitCondition::AllIdle => {
                        let wait_handles = handles.values_mut().map(|handle| {
                            handle.wait_for_state(*timeout, |state| {
                                state.direction == MotorDirection::Stop
                                    && state.floor.is_some()
                                    && !state.door_light
                                    && state.lights.iter().flatten().all(|on| !on)
                            })
                        });

                        try_join_all(wait_handles)
                            .await
                            .expect("Timedout waiting for AllIdle");
                    }
                    WaitCondition::ElevatorMoving { elevator } => {
                        let handle = handles.get_mut(elevator).unwrap();
                        handle
                            .wait_for_state(*timeout, |state| {
                                state.direction != MotorDirection::Stop
                            })
                            .await
                            .unwrap();
                    }
                    WaitCondition::ElevatorAtFloor { elevator, floor } => {
                        let handle = handles.get_mut(elevator).unwrap();
                        handle
                            .wait_for_state(*timeout, |state| state.floor == Some(*floor))
                            .await
                            .unwrap();
                    }
                    WaitCondition::DoorOpen { elevator, floor } => {
                        let handle = handles.get_mut(elevator).unwrap();
                        handle
                            .wait_for_state(*timeout, |state| {
                                state.floor == Some(*floor) && state.door_light
                            })
                            .await
                            .unwrap();
                    }
                    WaitCondition::OrderLight {
                        elevator,
                        order_type,
                        floor,
                        on,
                    } => {
                        if let Some(elevator) = elevator {
                            let handle = handles.get_mut(elevator).unwrap();
                            handle
                                .wait_for_state(*timeout, |state| {
                                    state.lights[floor.index()][order_type.index()] == *on
                                })
                                .await
                                .unwrap();
                        } else {
                            let mut wait_handles: FuturesUnordered<_> = handles
                                .values_mut()
                                .map(|handle| {
                                    handle.wait_for_state(*timeout, |state| {
                                        state.lights[floor.index()][order_type.index()] == *on
                                    })
                                })
                                .collect();

                            let res = wait_handles.next().await.unwrap();
                            res.expect("Timed out waiting for OrderLight");
                        }
                    }
                }
            }
            FATStep::SetObstruction { elevator, active } => {
                let connection = handles.get(elevator).unwrap();
                connection
                    .command_tx
                    .send(ElevatorCommand::SetObstruction { active: *active })
                    .await
                    .unwrap();

                trace_tx
                    .send(
                        OrchestratorEvent::ObstructionSet {
                            elevator: *elevator,
                            active: *active,
                        }
                        .into(),
                    )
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
                    .send(
                        OrchestratorEvent::MotorSet {
                            elevator: *elevator,
                            enabled: *enabled,
                        }
                        .into(),
                    )
                    .await
                    .unwrap();
            }
            FATStep::SetNetwork {
                connected,
                elevator,
            } => {
                network.set_connected(elevator, *connected).await.unwrap();

                trace_tx
                    .send(
                        OrchestratorEvent::NetworkConnectionSet {
                            elevator: *elevator,
                            connected: *connected,
                        }
                        .into(),
                    )
                    .await
                    .unwrap();
            }
            FATStep::SetPacketLoss { percent } => {
                network.set_packet_loss(*percent).await.unwrap();
                trace_tx
                    .send(OrchestratorEvent::PacketLossSet { percent: *percent }.into())
                    .await
                    .unwrap();
            }
            FATStep::SetStopButton { elevator, pressed } => {
                let connection = handles.get(elevator).unwrap();
                connection
                    .command_tx
                    .send(ElevatorCommand::SetStopButton { pressed: *pressed })
                    .await
                    .unwrap();

                trace_tx
                    .send(
                        OrchestratorEvent::StopButtonSet {
                            elevator: *elevator,
                            pressed: *pressed,
                        }
                        .into(),
                    )
                    .await
                    .unwrap();
            }
            FATStep::SetAlive { elevator, alive } => {
                network.set_elevator_alive(elevator, *alive).await.unwrap();
                trace_tx
                    .send(OrchestratorEvent::SetAlive(*alive).into())
                    .await
                    .unwrap();
            }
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
    let test = FATTest::new("MOCK-ALL-ACTIONS.yml").expect("Could not read test file");
    let (trace_tx, trace_rx) = mpsc::channel::<TraceEntry>(100);

    let elevator_connections = try_join_all(
        CONFIG
            .simulator_ips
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
