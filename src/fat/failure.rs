use crate::protocol::{Floor, OrderType};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum FATError {
    #[error("File system error occurred: {0}")]
    FileSystemError(#[from] std::io::Error),
    #[error("Failed to parse test configuration file: {0}")]
    ConfigLoadError(#[source] serde_yaml::Error),
    #[error("`${name}` is never bound by an earlier step")]
    UnboundVariable { name: String },
    #[error("`{name}` is bound more than once (rebound at {location})")]
    DuplicateBinding { name: String, location: String },
    #[error("Floor {floor:?} is out of bounds (max floors: {max_floors})")]
    InvalidFloor { floor: usize, max_floors: usize },
    #[error("Invalid order {order_type:?} at floor {floor:?}")]
    InvalidOrder { order_type: OrderType, floor: Floor },
    #[error("Packet loss percentage cannot exceed 100%, got {percent}%")]
    InvalidPacketLoss { percent: u8 },
    #[error("Multiple validation errors occurred:\n{}", .0.iter().map(|e| format!("  - {e}")).collect::<Vec<_>>().join("\n"))]
    ValidationErrors(Vec<FATError>),
}
