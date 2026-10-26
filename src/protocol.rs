use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::{
    fmt::Display,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Index / ID of a specific elevator
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize, Default, PartialOrd, Ord,
)]
pub struct ElevatorId(pub u8);

impl From<ElevatorId> for u8 {
    fn from(id: ElevatorId) -> Self {
        id.0
    }
}

impl From<u8> for ElevatorId {
    fn from(v: u8) -> Self {
        ElevatorId(v)
    }
}

impl Display for ElevatorId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ID-{}", self.0)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize, Default, PartialOrd, Ord,
)]
pub struct Floor(pub u8);

impl From<Floor> for u8 {
    fn from(floor: Floor) -> Self {
        floor.0
    }
}

impl From<usize> for Floor {
    fn from(v: usize) -> Self {
        Floor(v as u8)
    }
}

impl Display for Floor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl Floor {
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MotorDirection {
    Up,
    Down,
    #[default]
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum OrderType {
    HallUp = 0,
    HallDown = 1,
    Cab = 2,
}

impl OrderType {
    pub const ALL: [OrderType; 3] = [OrderType::HallUp, OrderType::HallDown, OrderType::Cab];
    pub const HALL: [OrderType; 2] = [OrderType::HallUp, OrderType::HallDown];

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub fn is_hall_order(&self) -> bool {
        *self == OrderType::HallDown || *self == OrderType::HallUp
    }
}

/// The observable state of one simulated elevator.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ElevatorState {
    pub id: ElevatorId,
    pub num_floors: usize,
    pub floor: Option<Floor>,
    /// Current direction of the motor.
    pub direction: MotorDirection,
    /// Set when the elevator has run past an end stop switch.
    pub out_of_bounds: bool,
    pub door_light: bool,
    pub stop_light: bool,
    pub floor_indicator: Option<Floor>,
    /// Lamp state per floor, indexed by [`OrderType::index`].
    /// # Example
    /// ```rust
    /// use elevator_orchestrator::protocol::{ElevatorState, Floor, OrderType};
    ///
    /// let state = ElevatorState {
    ///     lights: vec![[false; OrderType::ALL.len()]],
    ///     ..Default::default()
    /// };
    /// let floor = Floor(0);
    /// let order_type = OrderType::Cab;
    /// let _is_lit = state.lights[floor.index()][order_type.index()];
    /// ```
    pub lights: Vec<[bool; OrderType::ALL.len()]>,
    pub client_connected: bool,
}

impl ElevatorState {
    /// Returns a list of state update events based on the difference between two [`ElevatorState`]
    ///
    /// Empty list indicate no state change
    #[must_use]
    pub fn diff_event(&self, new_state: &ElevatorState) -> Vec<Event> {
        let mut events = Vec::new();

        if self.client_connected != new_state.client_connected {
            events.push(Event::ClientConnection {
                on: new_state.client_connected,
            });
        }

        if self.direction != new_state.direction {
            events.push(Event::MotorDirection {
                direction: new_state.direction,
            });
        }

        if let Some(floor) = new_state.floor
            && self.floor != new_state.floor
        {
            events.push(Event::FloorArrival { floor });
        }

        if let Some(floor) = self.floor
            && new_state.floor.is_none()
        {
            events.push(Event::FloorDeparture {
                floor,
                direction: new_state.direction,
            });
        }

        if self.floor_indicator != new_state.floor_indicator {
            events.push(Event::FloorIndicator {
                floor: new_state.floor_indicator,
            });
        }

        if self.door_light != new_state.door_light {
            events.push(Event::DoorLight {
                on: new_state.door_light,
            });
        }

        if self.stop_light != new_state.stop_light {
            events.push(Event::StopLight {
                on: new_state.stop_light,
            });
        }

        if self.out_of_bounds != new_state.out_of_bounds {
            if new_state.out_of_bounds {
                events.push(Event::OutOfBounds);
            } else {
                events.push(Event::BackInBounds);
            }
        }

        for floor in 0..self.num_floors {
            for order in OrderType::ALL {
                let current_state = new_state.lights[floor][order.index()];
                if self.lights[floor][order.index()] != current_state {
                    events.push(Event::OrderLight {
                        order,
                        floor: floor.into(),
                        on: current_state,
                    });
                }
            }
        }

        events
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Event {
    #[default]
    StartUp,
    ClientConnection {
        on: bool,
    },
    MotorDirection {
        direction: MotorDirection,
    },
    OrderLight {
        order: OrderType,
        floor: Floor,
        on: bool,
    },
    FloorIndicator {
        floor: Option<Floor>,
    },
    DoorLight {
        on: bool,
    },
    StopLight {
        on: bool,
    },
    FloorArrival {
        floor: Floor,
    },
    FloorDeparture {
        floor: Floor,
        direction: MotorDirection,
    },
    OutOfBounds,
    BackInBounds,
    ProtocolError {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Observation {
    /// Monotonically increasing per simulator
    pub seq: u64,
    /// Elevator id
    pub elevator_id: ElevatorId,
    /// Duration since the simulator started
    pub elapsed: Duration,
    /// Wall clock time of the event
    pub unix_us: u128,
    pub event: Event,
    #[serde(skip_serializing_if = "Config::is_not_verbose")]
    pub state: ElevatorState,
}

impl Observation {
    #[must_use]
    pub fn new(elevator_id: ElevatorId) -> Self {
        let unix_us = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros();

        Self {
            unix_us,
            seq: 0,
            elevator_id,
            elapsed: Duration::ZERO,
            event: Event::default(),
            state: ElevatorState::default(),
        }
    }

    /// Increment observation to next sequence
    #[must_use]
    pub fn increment(self, new_state: &ElevatorState, event: Event) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros();

        let delta = Duration::from_micros(now.saturating_sub(self.unix_us) as u64);

        Self {
            seq: self.seq + 1,
            elevator_id: self.elevator_id,
            elapsed: self.elapsed + delta,
            unix_us: now,
            state: new_state.clone(),
            event,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevatorCommand {
    /// Presses an order button. Released automatically unless `hold` is set.
    PressButton {
        order: OrderType,
        floor: Floor,
        hold: bool,
    },
    ReleaseButton {
        order: OrderType,
        floor: Floor,
    },
    SetStopButton {
        pressed: bool,
    },
    SetObstruction {
        active: bool,
    },
    /// Enable or disable motor function
    SetMotor {
        enabled: bool,
    },
    /// Reload simulator configuration and reset elevator state
    ReloadConfig,
}
