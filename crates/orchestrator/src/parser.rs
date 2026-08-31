use crate::CONFIG;
use elevator_protocol::{ElevatorId, Floor, OrderType};
use serde::{Deserialize, Serialize};
use serde_with::{DurationSeconds, serde_as};
use std::{
    fs::{self},
    path::Path,
    time::Duration,
};
use thiserror::Error;

// ---------- SETUP -------------------
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
pub struct FATSetup {
    pub elevator: ElevatorId,
    pub target_floor: Floor,
}

// ---------- STEPS --------------------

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

// ----------- VERIFICATION ------------------
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "spec", rename_all = "snake_case")]
pub enum FATVerification {
    CabOrderServed {
        elevator: ElevatorId,
        floor: Floor,
        within_seconds: u64,
    },
}

// --------------------------------------------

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
        Self::from_str(&contents)
    }

    fn from_str(contents: &str) -> Result<Self, FATError> {
        serde_yaml::from_str(contents).map_err(FATError::ConfigLoadError)
    }
}

#[derive(Error, Debug)]
pub enum FATError {
    #[error("File system error occurred: {0}")]
    FileSystemError(#[from] std::io::Error),
    #[error("Failed to parse test configuration file: {0}")]
    ConfigLoadError(#[source] serde_yaml::Error),
}
