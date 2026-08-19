use crate::TESTS_FOLDER;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self},
    path::Path,
};
use thiserror::Error;

#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OrderType {
    Cab,
    HallUp,
    HallDown,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
pub struct FATSetup {
    pub elevator: usize,
    pub target_floor: usize,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FATStep {
    InjectOrder {
        #[serde(rename = "type")]
        order_type: OrderType,
        #[serde(default)]
        elevator: Option<usize>,
        floor: usize,
    },
    Wait {
        seconds: u64,
    },
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "spec", rename_all = "snake_case")]
pub enum FATVerification {
    CabOrderServed {
        elevator: usize,
        floor: usize,
        within_seconds: u64,
    },
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
pub struct FATTest {
    pub setup: Vec<FATSetup>,
    pub steps: Vec<FATStep>,
    pub verify: Vec<FATVerification>,
}

impl FATTest {
    pub fn new(file_name: &str) -> Result<Self, FATError> {
        let file = Path::new(TESTS_FOLDER.as_str()).join(file_name);
        let contents = fs::read_to_string(&file)?;
        Self::from_str(&contents)
    }

    pub(crate) fn from_str(contents: &str) -> Result<Self, FATError> {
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
