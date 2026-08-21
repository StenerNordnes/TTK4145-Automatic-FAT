use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MotorDirection {
    Up,
    Down,
    #[default]
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    HallUp = 0,
    HallDown = 1,
    Cab = 2,
}

impl Button {
    pub const ALL: [Button; 3] = [Button::HallUp, Button::HallDown, Button::Cab];

    pub fn index(self) -> usize {
        self as usize
    }
}

/// The observable state of one simulated elevator.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ElevatorState {
    pub num_floors: usize,
    pub floor: Option<u8>,
    pub previous_floor: usize,
    /// Direction the elevator left `previous_floor` in
    pub departure_direction: MotorDirection,
    /// Current direction of the motor.
    pub direction: MotorDirection,
    /// Set when the elevator has run past an end stop switch.
    pub out_of_bounds: bool,
    pub door_light: bool,
    pub stop_button: bool,
    pub stop_light: bool,
    pub obstruction: bool,
    pub floor_indicator: Option<u8>,
    /// Pressed state per floor, indexed by [`Button::index`].
    pub buttons: Vec<[bool; 3]>,
    /// Lamp state per floor, indexed by [`Button::index`].
    pub lights: Vec<[bool; 3]>,
    pub client_connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Event {
    /// Full state dump
    #[default]
    StartUp,
    Snapshot,
    ClientConnected,
    ClientDisconnected,
    MotorDirection {
        direction: MotorDirection,
    },
    OrderLight {
        button: Button,
        floor: usize,
        on: bool,
    },
    FloorIndicator {
        floor: usize,
    },
    DoorLight {
        on: bool,
    },
    StopLight {
        on: bool,
    },
    ButtonPress {
        button: Button,
        floor: usize,
    },
    ButtonRelease {
        button: Button,
        floor: usize,
    },
    StopButton {
        pressed: bool,
    },
    Obstruction {
        active: bool,
    },
    FloorArrival {
        floor: u8,
    },
    FloorDeparture {
        floor: usize,
        direction: MotorDirection,
    },
    OutOfBounds {
        floor: usize,
    },
    BackInBounds {
        floor: usize,
    },
    ProtocolError {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// Monotonically increasing per simulator
    pub seq: u64,
    /// Elevator id
    pub elevator: u8,
    /// Milliseconds since the simulator started
    pub elapsed_ms: Duration,
    /// Wall clock time of the event
    pub unix_ms: Instant,
    pub event: Event,
    pub state: ElevatorState,
}

impl Observation {
    #[must_use]
    pub fn new(elevator: u8) -> Self {
        Self {
            seq: 0,
            elevator,
            elapsed_ms: Duration::ZERO,
            unix_ms: Instant::now(),
            event: Event::default(),
            state: ElevatorState::default(),
        }
    }

    pub fn set_elevator_state(&mut self, state: ElevatorState) {
        self.state = state;
    }

    /// Increment observation to next sequence
    pub fn increment(self, new_state: ElevatorState, event: Event) -> Self {
        let now = Instant::now();
        Self {
            seq: self.seq + 1,
            elevator: self.elevator,
            elapsed_ms: self.elapsed_ms + now.duration_since(self.unix_ms),
            unix_ms: now,
            state: new_state,
            event,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Presses an order button. Released automatically unless `hold` is set.
    PressButton {
        button: Button,
        floor: usize,
        hold: bool,
    },
    ReleaseButton {
        button: Button,
        floor: usize,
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
