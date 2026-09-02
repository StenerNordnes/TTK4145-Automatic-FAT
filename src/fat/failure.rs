use thiserror::Error;

#[derive(Error, Debug)]
pub enum FATError {
    #[error("File system error occurred: {0}")]
    FileSystemError(#[from] std::io::Error),
    #[error("Failed to parse test configuration file: {0}")]
    ConfigLoadError(#[source] serde_yaml::Error),
}

pub struct Failure;
pub struct StepError;
