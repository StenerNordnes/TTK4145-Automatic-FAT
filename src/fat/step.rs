use crate::fat::{ElevatorRef, WaitCondition};
use crate::protocol::{Floor, OrderType};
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
}
