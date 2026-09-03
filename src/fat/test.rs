use crate::{
    config::CONFIG,
    fat::{FATError, FATStep, verification::FATVerification},
    harness::Harness,
    protocol::{ElevatorCommand, ElevatorId, Floor, MotorDirection, OrderType},
    trace::OrchestratorEvent,
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self},
    path::Path,
    time::Duration,
};

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
pub struct FATSetup {
    pub elevator: ElevatorId,
    pub target_floor: Floor,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
pub struct FATTest {
    pub name: String,
    pub setup: Vec<FATSetup>,
    pub steps: Vec<FATStep>,
    pub verify: Vec<FATVerification>,
}

impl FATTest {
    pub fn new(file_name: &str) -> Result<Self, FATError> {
        let file = Path::new(&CONFIG.tests_folder).join(file_name);
        let contents = fs::read_to_string(&file)?;
        let test = Self::from_str(&contents)?;
        test.validate()
    }

    fn from_str(contents: &str) -> Result<Self, FATError> {
        serde_yaml::from_str(contents).map_err(FATError::ConfigLoadError)
    }

    fn validate(self) -> Result<Self, FATError> {
        let mut errors = Vec::new();

        for setup in &self.setup {
            if setup.target_floor.index() >= CONFIG.num_floors {
                errors.push(FATError::InvalidFloor {
                    floor: setup.target_floor.index(),
                    max_floors: CONFIG.num_floors,
                });
            }
        }

        let invalid_steps = self.steps.iter().filter_map(|step| match step {
            FATStep::InjectOrder {
                order_type,
                elevator,
                floor,
            } if *order_type == OrderType::HallDown && floor.index() == 0
                || *order_type == OrderType::HallUp && floor.index() == CONFIG.num_floors
                || floor.index() >= CONFIG.num_floors =>
            {
                Some(FATError::InvalidOrder {
                    order_type: *order_type,
                    floor: *floor,
                })
            }
            FATStep::SetPacketLoss { percent } if *percent > 100 => {
                Some(FATError::InvalidPacketLoss { percent: *percent })
            }
            _ => None,
        });

        errors.extend(invalid_steps);

        if !errors.is_empty() {
            return Err(FATError::ValidationErrors(errors));
        }

        Ok(self)
    }

    pub async fn run_setup(&self, harness: &mut Harness) -> Result<()> {
        for setup_step in &self.setup {
            harness
                .fleet
                .send_command(
                    &setup_step.elevator,
                    ElevatorCommand::PressButton {
                        order: OrderType::Cab,
                        floor: setup_step.target_floor,
                        hold: false,
                    },
                )
                .await
                .with_context(|| {
                    format!(
                        "Failed to send Cab order to elevator {:?} at floor {:?}",
                        setup_step.elevator, setup_step.target_floor
                    )
                })?;
        }

        // Wait for steady state
        harness
            .fleet
            .join_all(Duration::from_secs(30), |state| {
                let Some(target_setup) =
                    self.setup.iter().find(|&setup| setup.elevator == state.id)
                else {
                    return false;
                };

                let target_floor = target_setup.target_floor;

                state.direction == MotorDirection::Stop
                    && state.floor == Some(target_floor)
                    && !state.door_light
            })
            .await
            .context("Timed out waiting for elevators to settle after setup")
    }

    pub async fn run_steps(&self, harness: &mut Harness) -> Result<()> {
        for test_step in &self.steps {
            match test_step {
                FATStep::InjectOrder {
                    order_type,
                    elevator,
                    floor,
                } => {
                    harness
                        .fleet
                        .send_command(
                            elevator,
                            ElevatorCommand::PressButton {
                                floor: *floor,
                                order: *order_type,
                                hold: false,
                            },
                        )
                        .await
                        .with_context(|| format!("Failed to send PressButton command with {order_type:?} to elevator {elevator:?} at floor {floor:?}"))?;

                    harness
                        .tracer
                        .emit(OrchestratorEvent::OrderInjected {
                            elevator_id: *elevator,
                            order: *order_type,
                            floor: *floor,
                        })
                        .await?;
                }
                FATStep::Wait { seconds } => {
                    harness.tracer.emit(OrchestratorEvent::Wait).await?;
                    tokio::time::sleep(Duration::from_secs(*seconds)).await;
                }
                FATStep::WaitFor { timeout, until } => {
                    harness
                        .tracer
                        .emit(OrchestratorEvent::WaitFor(until.clone()))
                        .await?;

                    until.wait(harness, *timeout).await?;
                }
                FATStep::SetObstruction { elevator, active } => {
                    harness
                        .fleet
                        .send_command(
                            elevator,
                            ElevatorCommand::SetObstruction { active: *active },
                        )
                        .await
                        .with_context(|| {
                            format!("Failed to send SetObstruction command active: {active}")
                        })?;

                    harness
                        .tracer
                        .emit(OrchestratorEvent::ObstructionSet {
                            elevator: *elevator,
                            active: *active,
                        })
                        .await?;
                }
                FATStep::SetMotor { elevator, enabled } => {
                    harness
                        .fleet
                        .send_command(elevator, ElevatorCommand::SetMotor { enabled: *enabled })
                        .await
                        .with_context(|| {
                            format!("Failed to send SetMotor command enabled: {enabled}")
                        })?;

                    harness
                        .tracer
                        .emit(OrchestratorEvent::MotorSet {
                            elevator: *elevator,
                            enabled: *enabled,
                        })
                        .await?;
                }
                FATStep::SetNetwork {
                    connected,
                    elevator,
                } => {
                    harness
                        .network
                        .set_connected(elevator, *connected)
                        .await
                        .with_context(|| {
                            format!("Failed to set network connected: {connected} to elevator {elevator:?}")
                        })?;

                    harness
                        .tracer
                        .emit(OrchestratorEvent::NetworkConnectionSet {
                            elevator: *elevator,
                            connected: *connected,
                        })
                        .await?;
                }
                FATStep::SetPacketLoss { percent } => {
                    harness
                        .network
                        .set_packet_loss(*percent)
                        .await
                        .with_context(|| format!("Failed to set packet loss to {percent}%"))?;
                    harness
                        .tracer
                        .emit(OrchestratorEvent::PacketLossSet { percent: *percent })
                        .await?;
                }
                FATStep::SetStopButton { elevator, pressed } => {
                    harness
                        .fleet
                        .send_command(
                            elevator,
                            ElevatorCommand::SetStopButton { pressed: *pressed },
                        )
                        .await
                        .with_context(|| format!("Failed to send SetStopButton command to pressed: {pressed} for elevator {elevator:?}"))?;

                    harness
                        .tracer
                        .emit(OrchestratorEvent::StopButtonSet {
                            elevator: *elevator,
                            pressed: *pressed,
                        })
                        .await?;
                }
                FATStep::SetAlive { elevator, alive } => {
                    harness
                        .network
                        .set_elevator_alive(elevator, *alive)
                        .await
                        .with_context(|| {
                            format!(
                                "Failed to {} elevator {elevator:?} container",
                                if *alive { "ressurect" } else { "kill" }
                            )
                        })?;

                    harness
                        .tracer
                        .emit(OrchestratorEvent::SetAlive(*alive))
                        .await?;
                }
            }
        }
        Ok(())
    }

    pub async fn run(&self, harness: &mut Harness) -> Result<()> {
        harness
            .tracer
            .emit(OrchestratorEvent::Start(self.name.clone()))
            .await?;
        self.run_setup(harness).await?;
        harness
            .tracer
            .emit(OrchestratorEvent::SetupComplete)
            .await?;
        self.run_steps(harness).await?;
        harness.tracer.emit(OrchestratorEvent::TestComplete).await
    }
}
