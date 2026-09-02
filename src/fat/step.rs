use crate::fat::WaitCondition;
use crate::protocol::{ElevatorId, Floor, OrderType};
use serde::{Deserialize, Serialize};
use serde_with::{DurationSeconds, serde_as};
use std::time::Duration;

#[serde_as]
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FATStep {
    InjectOrder {
        order_type: OrderType,
        #[serde(default)]
        elevator: ElevatorId,
        floor: Floor,
    },
    SetObstruction {
        elevator: ElevatorId,
        active: bool,
    },
    SetMotor {
        elevator: ElevatorId,
        enabled: bool,
    },
    SetNetwork {
        elevator: ElevatorId,
        connected: bool,
    },
    SetPacketLoss {
        percent: u8,
    },
    SetStopButton {
        elevator: ElevatorId,
        pressed: bool,
    },
    Wait {
        seconds: u64,
    },
    WaitFor {
        until: WaitCondition,
        #[serde(rename = "timeout_seconds")]
        #[serde_as(as = "DurationSeconds<u64>")]
        timeout: Duration,
    },
    SetAlive {
        elevator: ElevatorId,
        alive: bool,
    },
}
