use crate::{
    fat::{ElevatorRef, reference::ElevatorMatch},
    protocol::{Floor, MotorDirection},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "spec", rename_all = "snake_case")]
pub enum FATVerification {
    CabOrderServed {
        elevator: ElevatorRef,
        floor: Floor,
        within_seconds: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clock_starts_at: Option<String>,
    },

    HallOrderServed {
        floor: Floor,
        direction: MotorDirection,
        #[serde(default)]
        served_by: ElevatorMatch,
        within_seconds: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clock_starts_at: Option<String>,
    },

    NoServiceAfter {
        elevator: ElevatorRef,
        floor: Floor,
        after: String,
    },

    DoorOpenDuration {
        elevator: ElevatorRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        floor: Option<Floor>,
        minimum_seconds: u64,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Verdict {
    /// The verify step
    pub rule: FATVerification,
    pub passed: bool,
    /// Reason for failing
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
