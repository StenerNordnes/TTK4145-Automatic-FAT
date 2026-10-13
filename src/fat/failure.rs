use std::collections::{HashMap, HashSet};

use crate::{
    config::CONFIG,
    protocol::{ElevatorId, Floor, MotorDirection, OrderType},
};
use serde::{Deserialize, Serialize};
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
    #[error("Elevator {elevator:?} is defined more than once in setup")]
    DuplicateElevatorSetup { elevator: ElevatorId },
    #[error("Invalid order {order_type:?} at floor {floor:?}")]
    InvalidOrder { order_type: OrderType, floor: Floor },
    #[error("Packet loss percentage cannot exceed 100%, got {percent}%")]
    InvalidPacketLoss { percent: u8 },
    #[error("Max recursion depth exceeded")]
    RecursionDepthExceeded,
    #[error("Multiple validation errors occurred:\n{}", .0.iter().map(|e| format!("  - {e}")).collect::<Vec<_>>().join("\n"))]
    ValidationErrors(Vec<FATError>),
}

#[derive(Error, Debug, Serialize, Deserialize)]
pub enum InvariantError {
    #[error("Elevator {elevator_id:?} closed its door too fast. Duration: {duration_ms}ms. Minimum: ({})", CONFIG.door_open_min_duration_millis)]
    DoorTiming {
        elevator_id: ElevatorId,
        duration_ms: u128,
        unix_us: u128,
    },
    #[error("Elevator {elevator_id:?} turned on cab light of floor {floor:?} when not supposed to")]
    CabOrderIsolation {
        elevator_id: ElevatorId,
        floor: Floor,
        unix_us: u128,
    },
    #[error(
        "Some cab orders were never serviced:\n{}",
        .0.iter()
            .map(|(id, floors)| format!("  - Elevator {id:?}: {floors:?}"))
            .collect::<Vec<_>>()
            .join("\n")
    )]
    LostCabOrders(HashMap<ElevatorId, HashSet<Floor>>),
    #[error("Elevator {elevator_id:?} moved with the door open")]
    MovementWithDoorOpen {
        elevator_id: ElevatorId,
        unix_us: u128,
    },
    #[error("Elevator {elevator_id:?} opened its door between floors")]
    DoorOpenBetweenFloors {
        elevator_id: ElevatorId,
        unix_us: u128,
    },
    #[error("Elevator {elevator_id:?} moved while obstructed")]
    MovementWhileObstructed {
        elevator_id: ElevatorId,
        unix_us: u128,
    },
    #[error("Elevator {elevator_id:?} had closed doors while obstructed")]
    DoorClosedWhileObstructed {
        elevator_id: ElevatorId,
        unix_us: u128,
    },
    #[error("Elevator {elevator_id:?} left floor {floor:?} with unserviced {order:?} order")]
    LeaveUnservicedOrder {
        elevator_id: ElevatorId,
        floor: Floor,
        order: OrderType,
        unix_us: u128,
    },
    #[error(
        "Some hall orders were never serviced:\n{}",
        .0.iter()
            .map(|(id, floors)| format!("  - Elevator {id:?}: {floors:?}"))
            .collect::<Vec<_>>()
            .join("\n")
    )]
    LostHallOrders(HashMap<ElevatorId, HashSet<(OrderType, Floor)>>),
    #[error(
        "Elevator {elevator_id:?} cleared {order:?} at floor {floor:?} without it being serviced"
    )]
    ClearedUnservicedOrder {
        elevator_id: ElevatorId,
        floor: Floor,
        order: OrderType,
        unix_us: u128,
    },
    #[error(
        "Elevator {elevator_id:?} illegally cleared {order_type:?} at floor {floor:?} while moving in direction {direction:?}"
    )]
    IllegalDirectionalClearance {
        elevator_id: ElevatorId,
        floor: Floor,
        unix_us: u128,
        direction: MotorDirection,
        order_type: OrderType,
    },
    #[error("Elevator {elevator_id:?} stopped between floors")]
    StoppedBetweenFloors {
        elevator_id: ElevatorId,
        unix_us: u128,
    },
    #[error("Order {order:?} at floor {floor:?} was not confirmed within {:?}", CONFIG.order_confirmation_timeout_millis)]
    OrderConfirmationTimeout {
        order: OrderType,
        floor: Floor,
        unix_us: u128,
    },
    #[error("Elevator {elevator_id:?} closed the door {duration_ms}ms after obstruction")]
    ObstructionDoorTiming {
        elevator_id: ElevatorId,
        duration_ms: u128,
        unix_us: u128,
    },
}
