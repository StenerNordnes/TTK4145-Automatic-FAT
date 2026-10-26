use crate::{
    fat::ElevatorRef,
    harness::Harness,
    protocol::{ElevatorId, Floor, MotorDirection, OrderType},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{fmt::Display, time::Duration};

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "condition", rename_all = "snake_case")]
pub enum WaitCondition {
    AnyElevatorMoving,
    AllIdle,
    ElevatorMoving {
        elevator: ElevatorRef,
    },
    ElevatorAtFloor {
        elevator: ElevatorRef,
        floor: Floor,
    },
    DoorOpen {
        elevator: ElevatorRef,
        floor: Floor,
    },
    OrderLight {
        // Can be omitted on hall orders
        #[serde(default)]
        elevator: Option<ElevatorRef>,
        order_type: OrderType,
        floor: Floor,
        on: bool,
    },
}

impl WaitCondition {
    pub async fn wait(
        &self,
        harness: &Harness,
        timeout: &Duration,
        exclude: Option<ElevatorId>,
    ) -> Result<Option<ElevatorId>> {
        match self {
            WaitCondition::AnyElevatorMoving => harness
                .fleet
                .race_for_state(*timeout, exclude, |state| {
                    state.direction != MotorDirection::Stop
                })
                .await
                .map(Some)
                .context("Timed out waiting for AnyElevatorMoving"),

            WaitCondition::AllIdle => harness
                .fleet
                .join_all(*timeout, exclude, |state| {
                    state.direction == MotorDirection::Stop
                        && state.floor.is_some()
                        && !state.door_light
                        && state.lights.iter().flatten().all(|on| !on)
                        && state.client_connected
                })
                .await
                .map(|()| None)
                .context("Timedout waiting for AllIdle"),

            WaitCondition::ElevatorMoving { elevator } => harness
                .fleet
                .wait_for_elevator(*timeout, &harness.resolve_variable(elevator)?, |state| {
                    state.direction != MotorDirection::Stop
                })
                .await
                .map(|()| None)
                .context("Timed out waiting for ElevatorMoving"),

            WaitCondition::ElevatorAtFloor { elevator, floor } => harness
                .fleet
                .wait_for_elevator(*timeout, &harness.resolve_variable(elevator)?, |state| {
                    state.floor == Some(*floor)
                })
                .await
                .map(|()| None)
                .context("Timed out waiting for ElevatorAtFloor"),

            WaitCondition::DoorOpen { elevator, floor } => harness
                .fleet
                .wait_for_elevator(*timeout, &harness.resolve_variable(elevator)?, |state| {
                    state.floor == Some(*floor) && state.door_light
                })
                .await
                .map(|()| None)
                .context("Timed out waiting for DoorOpen"),

            WaitCondition::OrderLight {
                elevator,
                order_type,
                floor,
                on,
            } => {
                if let Some(elevator) = elevator {
                    let id = harness.resolve_variable(elevator)?;
                    harness
                        .fleet
                        .wait_for_elevator(*timeout, &id, |state| {
                            state.lights[floor.index()][order_type.index()] == *on
                        })
                        .await
                        .map(|()| None)
                        .with_context(|| format!("Timed out waiting for {order_type:?} order for {elevator:?} at floor {floor:?} turning {on}"))
                } else {
                    harness
                        .fleet
                        .race_for_transition(*timeout, exclude, |state| {
                            state.lights[floor.index()][order_type.index()] == *on
                        })
                        .await
                        .map(Some)
                        .with_context(|| format!("Timed out waiting for {order_type:?} order at floor {floor:?} turning {on}"))
                }
            }
        }
    }
}

impl Display for WaitCondition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WaitCondition::AnyElevatorMoving => write!(f, "Waiting for any moving elevator"),
            WaitCondition::AllIdle => write!(f, "Waiting until all idle"),
            WaitCondition::ElevatorMoving { elevator } => {
                write!(f, "Waiting until elevator {elevator} starts moving")
            }
            WaitCondition::ElevatorAtFloor { elevator, floor } => {
                write!(f, "Waiting until elevator {elevator} is at floor {floor}")
            }
            WaitCondition::DoorOpen { elevator, floor } => {
                write!(
                    f,
                    "Waiting until elevator {elevator} has door open at floor {floor}"
                )
            }
            WaitCondition::OrderLight {
                elevator,
                order_type,
                floor,
                on,
            } => {
                let on_text = if *on { "on" } else { "off" };

                let elevator_text = if let Some(elev) = elevator {
                    format!("for elevator {elev}")
                } else {
                    String::new()
                };

                write!(
                    f,
                    "Waiting until {order_type:?} order light is {on_text} af floor {floor} {elevator_text}"
                )
            }
        }
    }
}
