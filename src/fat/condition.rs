use crate::{
    harness::Harness,
    protocol::{ElevatorId, Floor, MotorDirection, OrderType},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "condition", rename_all = "snake_case")]
pub enum WaitCondition {
    AnyElevatorMoving,
    AllIdle,
    ElevatorMoving {
        elevator: ElevatorId,
    },
    ElevatorAtFloor {
        elevator: ElevatorId,
        floor: Floor,
    },
    DoorOpen {
        elevator: ElevatorId,
        floor: Floor,
    },
    OrderLight {
        // Can be omitted on hall orders
        #[serde(default)]
        elevator: Option<ElevatorId>,
        order_type: OrderType,
        floor: Floor,
        on: bool,
    },
}

impl WaitCondition {
    pub async fn wait(
        &self,
        harness: &mut Harness,
        timeout: Duration,
    ) -> Result<Option<ElevatorId>> {
        match self {
            WaitCondition::AnyElevatorMoving => harness
                .fleet
                .race_for(timeout, |state| state.direction != MotorDirection::Stop)
                .await
                .map(Some)
                .context("Timed out waiting for AnyElevatorMoving"),

            WaitCondition::AllIdle => harness
                .fleet
                .join_all(timeout, |state| {
                    state.direction == MotorDirection::Stop
                        && state.floor.is_some()
                        && !state.door_light
                        && state.lights.iter().flatten().all(|on| !on)
                })
                .await
                .map(|()| None)
                .context("Timedout waiting for AllIdle"),

            WaitCondition::ElevatorMoving { elevator: id } => harness
                .fleet
                .wait_for_elevator(timeout, id, |state| state.direction != MotorDirection::Stop)
                .await
                .map(|()| None)
                .context("Timed out waiting for ElevatorMoving"),

            WaitCondition::ElevatorAtFloor {
                elevator: id,
                floor,
            } => harness
                .fleet
                .wait_for_elevator(timeout, id, |state| state.floor == Some(*floor))
                .await
                .map(|()| None)
                .context("Timed out waiting for ElevatorAtFloor"),

            WaitCondition::DoorOpen {
                elevator: id,
                floor,
            } => harness
                .fleet
                .wait_for_elevator(timeout, id, |state| {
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
                    harness
                        .fleet
                        .wait_for_elevator(timeout, elevator, |state| {
                            state.lights[floor.index()][order_type.index()] == *on
                        })
                        .await
                        .map(|()| None)
                        .with_context(|| format!("Timed out waiting for {order_type:?} order for {elevator:?} at floor {floor:?} turning {on}"))
                } else {
                    harness
                        .fleet
                        .race_for(timeout, |state| {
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
