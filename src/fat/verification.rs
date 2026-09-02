use crate::protocol::{ElevatorId, Floor};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "spec", rename_all = "snake_case")]
pub enum FATVerification {
    CabOrderServed {
        elevator: ElevatorId,
        floor: Floor,
        within_seconds: u64,
    },
}
