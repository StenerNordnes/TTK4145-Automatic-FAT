use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MotorDirection {
    Up,
    Down,
    #[default]
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderType {
    HallUp = 0,
    HallDown = 1,
    Cab = 2,
}

impl OrderType {
    pub const ALL: [OrderType; 3] = [OrderType::HallUp, OrderType::HallDown, OrderType::Cab];

    pub fn index(self) -> usize {
        self as usize
    }
}

/// The observable state of one simulated elevator.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ElevatorState {
    pub floor: Option<u8>,
    /// Current direction of the motor.
    pub direction: MotorDirection,
    /// Set when the elevator has run past an end stop switch.
    pub out_of_bounds: bool,
    pub door_light: bool,
    pub stop_light: bool,
    pub floor_indicator: Option<u8>,
    /// Lamp state per floor, indexed by [`OrderType::index`].
    pub lights: Vec<[bool; OrderType::ALL.len()]>,
    pub client_connected: bool,
}

impl ElevatorState {
    /// Returns a list of state update events based on the difference between two [`ElevatorState`]
    ///
    /// Empty list indicate no state change
    pub fn diff_event(&self, new_state: &ElevatorState) -> Vec<Event> {
        let mut events = Vec::new();

        if self.client_connected != new_state.client_connected {
            events.push(Event::ClientConnection {
                on: new_state.client_connected,
            })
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
            events.push(Event::OutOfBounds);
        }

        for floor in 0..self.lights.len() {
            for order in OrderType::ALL {
                let current_state = new_state.lights[floor][order.index()];
                if self.lights[floor][order.index()] != current_state {
                    events.push(Event::OrderLight {
                        order,
                        floor: floor as u8,
                        on: current_state,
                    });
                }
            }
        }

        events
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Event {
    /// Full state dump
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
        floor: u8,
        on: bool,
    },
    FloorIndicator {
        floor: Option<u8>,
    },
    DoorLight {
        on: bool,
    },
    StopLight {
        on: bool,
    },
    FloorArrival {
        floor: u8,
    },
    FloorDeparture {
        floor: u8,
        direction: MotorDirection,
    },
    OutOfBounds,
    // BackInBounds,
    ProtocolError {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// Monotonically increasing per simulator
    pub seq: u64,
    /// Elevator id
    pub elevator_id: u8,
    /// Duration since the simulator started
    pub elapsed: Duration,
    /// Wall clock time of the event
    pub unix_us: u128,
    pub event: Event,
    pub state: ElevatorState,
}

impl Observation {
    #[must_use]
    pub fn new(elevator_id: u8) -> Self {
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
        floor: u8,
        hold: bool,
    },
    ReleaseButton {
        order: OrderType,
        floor: u8,
    },
    SetStopButton {
        pressed: bool,
    },
    SetObstruction {
        active: bool,
    },
    /// Manual motor override
    SetMotor {
        direction: MotorDirection,
    },
}
