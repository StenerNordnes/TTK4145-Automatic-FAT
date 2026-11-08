use crate::config::CONFIG;
use crate::fat::{ElevatorRef, WaitCondition};
use crate::harness::Harness;
use crate::protocol::{ElevatorCommand, Floor, OrderType};
use crate::trace::OrchestratorEvent;
use anyhow::{Context, Result};
use itertools::Itertools;
use rand::RngExt;
use rand::seq::{IndexedRandom, IteratorRandom};
use serde::{Deserialize, Serialize};
use serde_with::{DurationSeconds, serde_as};
use std::time::Duration;

#[serde_as]
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FATStep {
    InjectOrder {
        order_type: OrderType,
        elevator: ElevatorRef,
        floor: Floor,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_time_as: Option<String>,
    },
    SetObstruction {
        elevator: ElevatorRef,
        active: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_time_as: Option<String>,
    },
    SetMotor {
        elevator: ElevatorRef,
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_time_as: Option<String>,
    },
    SetNetwork {
        elevator: ElevatorRef,
        connected: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_time_as: Option<String>,
    },
    SetPacketLoss {
        percent: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_time_as: Option<String>,
    },
    SetStopButton {
        elevator: ElevatorRef,
        pressed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_time_as: Option<String>,
    },
    Wait {
        seconds: u64,
    },
    WaitFor {
        until: WaitCondition,
        #[serde(rename = "timeout_seconds")]
        #[serde_as(as = "DurationSeconds<u64>")]
        timeout: Duration,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_as: Option<ElevatorRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_time_as: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exclude: Option<ElevatorRef>,
    },
    SetAlive {
        elevator: ElevatorRef,
        alive: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_time_as: Option<String>,
    },
    Repeat {
        times: u32,
        steps: Vec<FATStep>,
    },
    InjectRandomOrder,
}

impl FATStep {
    pub async fn execute(&self, harness: &mut Harness) -> Result<()> {
        match self {
            FATStep::InjectOrder {
                order_type,
                elevator,
                floor,
                capture_time_as,
            } => {
                let id = harness.resolve_variable(elevator)?;

                let mut confirmed = false;
                for attempt in 1..=CONFIG.max_order_retries {
                    harness
                    .fleet
                    .send_command(
                        &id,
                        ElevatorCommand::PressButton {
                            floor: *floor,
                            order: *order_type,
                            hold: false,
                        },
                    )
                    .await
                    .with_context(|| format!("Failed to send PressButton command with {order_type:?} to elevator {elevator:?} at floor {floor:?}"))?;

                    harness.tracer.emit(OrchestratorEvent::OrderInjected {
                        elevator_id: id,
                        order: *order_type,
                        floor: *floor,
                        attempt,
                    })?;

                    confirmed = harness
                        .fleet
                        .wait_for_elevator(CONFIG.order_confirmation_timeout_millis, &id, |state| {
                            state.lights[floor.index()][order_type.index()]
                                || (state.door_light && state.floor == Some(*floor))
                        })
                        .await
                        .is_ok();

                    if confirmed {
                        break;
                    }
                }

                if !confirmed {
                    harness.tracer.emit(OrchestratorEvent::OrderUnconfirmed {
                        elevator_id: id,
                        order: *order_type,
                        floor: *floor,
                    })?;
                }

                harness.bind_time(capture_time_as);
            }
            FATStep::Wait { seconds } => {
                harness
                    .tracer
                    .emit(OrchestratorEvent::Wait { seconds: *seconds })?;
                tokio::time::sleep(Duration::from_secs(*seconds)).await;
            }
            FATStep::WaitFor {
                timeout,
                until,
                capture_as,
                capture_time_as,
                exclude,
            } => {
                harness
                    .tracer
                    .emit(OrchestratorEvent::WaitFor(until.clone()))?;

                let exclude = exclude
                    .as_ref()
                    .map(|r| harness.resolve_variable(r))
                    .transpose()?;

                if let Some(id) = until.wait(harness, timeout, exclude).await?
                    && let Some(name) = capture_as
                {
                    harness.bind_variable(name, id);
                    harness.tracer.emit(OrchestratorEvent::Captured {
                        name: name.clone(),
                        elevator: id,
                    })?;
                }

                // Bind time to when the condition is met
                harness.bind_time(capture_time_as);
            }
            FATStep::SetObstruction {
                elevator,
                active,
                capture_time_as,
            } => {
                let id = harness.resolve_variable(elevator)?;

                harness
                    .fleet
                    .send_command(&id, ElevatorCommand::SetObstruction { active: *active })
                    .await
                    .with_context(|| {
                        format!("Failed to send SetObstruction command active: {active}")
                    })?;

                harness.bind_time(capture_time_as);

                harness.tracer.emit(OrchestratorEvent::ObstructionSet {
                    elevator: id,
                    active: *active,
                })?;
            }
            FATStep::SetMotor {
                elevator,
                enabled,
                capture_time_as,
            } => {
                let id = harness.resolve_variable(elevator)?;

                harness
                    .fleet
                    .send_command(&id, ElevatorCommand::SetMotor { enabled: *enabled })
                    .await
                    .with_context(|| {
                        format!("Failed to send SetMotor command enabled: {enabled}")
                    })?;

                harness.bind_time(capture_time_as);

                harness.tracer.emit(OrchestratorEvent::MotorSet {
                    elevator: id,
                    enabled: *enabled,
                })?;
            }
            FATStep::SetNetwork {
                connected,
                elevator,
                capture_time_as,
            } => {
                let id = harness.resolve_variable(elevator)?;

                harness
                    .network
                    .set_connected(&id, *connected)
                    .await
                    .with_context(|| {
                        format!(
                            "Failed to set network connected: {connected} to elevator {elevator:?}"
                        )
                    })?;

                harness.bind_time(capture_time_as);

                harness
                    .tracer
                    .emit(OrchestratorEvent::NetworkConnectionSet {
                        elevator: id,
                        connected: *connected,
                    })?;
            }
            FATStep::SetPacketLoss {
                percent,
                capture_time_as,
            } => {
                harness
                    .network
                    .set_packet_loss_all(*percent)
                    .await
                    .with_context(|| format!("Failed to set packet loss to {percent}%"))?;

                harness.bind_time(capture_time_as);

                harness
                    .tracer
                    .emit(OrchestratorEvent::PacketLossSet { percent: *percent })?;
            }
            FATStep::SetStopButton {
                elevator,
                pressed,
                capture_time_as,
            } => {
                let id = harness.resolve_variable(elevator)?;

                harness
                    .fleet
                    .send_command(
                        &id,
                        ElevatorCommand::SetStopButton { pressed: *pressed },
                    )
                    .await
                    .with_context(|| format!("Failed to send SetStopButton command to pressed: {pressed} for elevator {elevator:?}"))?;

                harness.bind_time(capture_time_as);

                harness.tracer.emit(OrchestratorEvent::StopButtonSet {
                    elevator: id,
                    pressed: *pressed,
                })?;
            }
            FATStep::SetAlive {
                elevator,
                alive,
                capture_time_as,
            } => {
                let id = harness.resolve_variable(elevator)?;

                harness
                    .network
                    .set_elevator_alive(&id, *alive)
                    .await
                    .with_context(|| {
                        format!(
                            "Failed to {} elevator {elevator:?} container",
                            if *alive { "ressurect" } else { "kill" }
                        )
                    })?;

                harness.bind_time(capture_time_as);

                harness.tracer.emit(OrchestratorEvent::SetAlive {
                    elevator: id,
                    alive: *alive,
                })?;
            }
            FATStep::Repeat { times, steps } => {
                for _ in 0..*times {
                    for step in steps {
                        Box::pin(step.execute(harness)).await?;
                    }
                }
            }
            FATStep::InjectRandomOrder => {
                let rng = &mut harness.rng;

                let id = harness
                    .fleet
                    .get_elevators()
                    .into_iter()
                    .sorted_by_key(|id| *id)
                    .choose(rng)
                    .context("Cannot choose a random elevator from an empty fleet")?;

                let order = OrderType::ALL
                    .choose(rng)
                    .context("No order types available")?
                    .to_owned();

                let floor = match order {
                    OrderType::Cab => rng.random_range(0..CONFIG.num_floors),
                    OrderType::HallUp => rng.random_range(0..CONFIG.num_floors - 1),
                    OrderType::HallDown => rng.random_range(1..CONFIG.num_floors),
                }
                .into();

                let mut confirmed = false;
                for attempt in 1..=CONFIG.max_order_retries {
                    harness
                    .fleet
                    .send_command(
                        &id,
                        ElevatorCommand::PressButton {
                            floor,
                            order,
                            hold: false,
                        },
                    )
                    .await
                    .with_context(|| format!("Failed to send PressButton command with {order:?} to elevator {id:?} at floor {floor:?}"))?;

                    harness.tracer.emit(OrchestratorEvent::OrderInjected {
                        elevator_id: id,
                        order,
                        floor,
                        attempt,
                    })?;

                    confirmed = harness
                        .fleet
                        .wait_for_elevator(CONFIG.order_confirmation_timeout_millis, &id, |state| {
                            state.lights[floor.index()][order.index()]
                                || (state.door_light && state.floor == Some(floor))
                        })
                        .await
                        .is_ok();

                    if confirmed {
                        break;
                    }
                }

                if !confirmed {
                    harness.tracer.emit(OrchestratorEvent::OrderUnconfirmed {
                        elevator_id: id,
                        order,
                        floor,
                    })?;
                }
            }
        }
        Ok(())
    }

    pub fn validate_repeat(&self, depth: u32) -> Result<()> {
        if let FATStep::Repeat { steps, .. } = self {
            let depth = depth + 1;

            anyhow::ensure!(depth <= 100, "maximum repeat nesting depth of 100 exceeded");

            steps
                .iter()
                .try_for_each(|step| step.validate_repeat(depth))?;
        }

        Ok(())
    }
}
