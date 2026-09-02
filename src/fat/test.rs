use crate::{
    config::CONFIG,
    fat::{FATError, FATStep, verification::FATVerification},
    protocol::{ElevatorId, Floor},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self},
    path::Path,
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
        Self::from_str(&contents)
    }

    fn from_str(contents: &str) -> Result<Self, FATError> {
        serde_yaml::from_str(contents).map_err(FATError::ConfigLoadError)
    }
}
