use serde::{Deserialize, Serialize};

use crate::protocol::{ElevatorId, Floor, OrderType};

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
