use elevator_protocol::{
    ElevatorCommand, ElevatorState, Event, MotorDirection, Observation, OrderType,
};
use std::net::SocketAddrV4;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{broadcast, mpsc};
use tokio::time::interval;

use crate::NUM_FLOORS;
use crate::trace::TraceEntry;

#[derive(Debug)]
pub struct ElevatorConnection {
    stream: TcpStream,
    pub id: u8,
}

impl ElevatorConnection {
    pub async fn new(target_address: SocketAddrV4) -> std::io::Result<Self> {
        let stream = TcpStream::connect(target_address).await?;

        Ok(Self {
            stream,
            // Last octet in the ip specifies the ID
            id: target_address.ip().octets()[3],
        })
    }

    // --------- STATE GETTERS ----------------

    /// Helper to send a 4-byte command and read the 4-byte response
    async fn request_state(&mut self, request: &[u8; 4]) -> [u8; 4] {
        self.stream.write_all(request).await.unwrap();
        let mut response: [u8; 4] = [0; 4];
        self.stream.read_exact(&mut response).await.unwrap();
        response
    }

    /// Query the current floor sensor (None if between floors)
    async fn get_floor(&mut self) -> Option<u8> {
        let request: [u8; 4] = [7, 0, 0, 0];
        let response = self.request_state(&request).await;

        if response[1] == 1 {
            Some(response[2])
        } else {
            None
        }
    }

    /// Query if an order button is physically pressed
    async fn get_order_button(&mut self, order: OrderType, floor: u8) -> bool {
        let request: [u8; 4] = [6, order as u8, floor, 0];
        let response = self.request_state(&request).await;
        response[1] != 0
    }

    /// Query if the stop button is pressed
    async fn get_stop_button(&mut self) -> bool {
        let request: [u8; 4] = [8, 0, 0, 0];
        let response = self.request_state(&request).await;
        response[1] != 0
    }

    /// Query if the obstruction switch is active
    async fn get_obstruction(&mut self) -> bool {
        let request: [u8; 4] = [9, 0, 0, 0];
        let response = self.request_state(&request).await;
        response[1] != 0
    }

    /// Query the floor indicator lamp (None if inactive)
    async fn get_floor_lamp(&mut self) -> Option<u8> {
        let request: [u8; 4] = [11, 0, 0, 0];
        let response = self.request_state(&request).await;

        if response[1] == 1 {
            Some(response[2])
        } else {
            None
        }
    }

    /// Query if the door open lamp/timer is active
    async fn get_door_open(&mut self) -> bool {
        let request: [u8; 4] = [12, 0, 0, 0];
        let response = self.request_state(&request).await;
        response[1] != 0
    }

    /// Query if a specific order button light is lit
    async fn get_order_lamp(&mut self, order: OrderType, floor: u8) -> bool {
        let request: [u8; 4] = [13, order as u8, floor, 0];
        let response = self.request_state(&request).await;
        response[1] != 0
    }

    /// Query if the elevator has driven out of bounds
    async fn get_out_of_bounds(&mut self) -> bool {
        let request: [u8; 4] = [14, 0, 0, 0];
        let response = self.request_state(&request).await;
        response[1] != 0
    }

    /// Query the current motor direction
    async fn get_motor_direction(&mut self) -> MotorDirection {
        let request: [u8; 4] = [16, 0, 0, 0];
        let response = self.request_state(&request).await;
        match response[1] {
            0 => MotorDirection::Down,
            2 => MotorDirection::Up,
            _ => MotorDirection::Stop,
        }
    }

    // ------------- Commands -----------------

    fn send_order(&mut self, order: OrderType, floor: usize) {
        let request: [u8; 4] = [10, order as u8, floor as u8, 0];
        // Fire and forget
        self.stream.try_write(&request).unwrap();
    }

    /// Build full elevator state
    async fn build_state(&mut self) -> ElevatorState {
        // Done synchronously as async performance gain is negligible
        // and not possible due to  mutable reference to self in getters without a mutex,
        // which reduces to sequential calling anyway without synchronization overhead
        let floor = self.get_floor().await;
        let stop_button = self.get_stop_button().await;
        let obstruction = self.get_obstruction().await;
        let floor_indicator = self.get_floor_lamp().await;
        let door_light = self.get_door_open().await;
        let out_of_bounds = self.get_out_of_bounds().await;
        let direction = self.get_motor_direction().await;

        let mut buttons: Vec<[bool; 3]> = Vec::with_capacity(*NUM_FLOORS);
        let mut lights: Vec<[bool; 3]> = Vec::with_capacity(*NUM_FLOORS);

        for floor in 0..*NUM_FLOORS {
            let mut floor_buttons = [false; OrderType::ALL.len()];
            let mut floor_lights = [false; OrderType::ALL.len()];

            for (i, &order) in OrderType::ALL.iter().enumerate() {
                floor_buttons[i] = self.get_order_button(order, floor as u8).await;
                floor_lights[i] = self.get_order_lamp(order, floor as u8).await;
            }

            buttons.push(floor_buttons);
            lights.push(floor_lights);
        }

        ElevatorState {
            out_of_bounds,
            floor,
            direction,
            obstruction,
            floor_indicator,
            stop_button,
            door_light,
            buttons,
            lights,
            ..Default::default()
        }
    }

    pub fn spawn_actor(
        mut self,
        tx: broadcast::Sender<TraceEntry>,
    ) -> mpsc::Sender<ElevatorCommand> {
        let (command_tx, mut command_rx) = mpsc::channel::<ElevatorCommand>(32);

        tokio::spawn(async move {
            let mut ticker = interval(Duration::from_millis(10));
            let mut prev_observation = Observation::new(self.id);

            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        let current_state = self.build_state().await;

                        let events = prev_observation.state.diff_event(&current_state);

                        // Replace with events.is_empty() when diff_event is comprehensive enough
                        if current_state == prev_observation.state {
                            continue;
                        }

                        // Placeholder for now
                        if events.is_empty() {
                            let new_observation = prev_observation.increment(&current_state, Event::Snapshot);
                            prev_observation = new_observation.clone();
                            if tx.send(TraceEntry::Observation(new_observation)).is_err() {
                                break;
                            }
                        }

                        for event in events {
                            let new_observation = prev_observation.increment(&current_state, event);
                            prev_observation = new_observation.clone();
                            if tx.send(TraceEntry::Observation(new_observation)).is_err() {
                                break;
                            }
                        }
                    }

                    Some(command) = command_rx.recv() => {
                        match command {
                            ElevatorCommand::PressButton { order, floor, hold } => {
                                self.send_order(order, floor);
                            },
                            ElevatorCommand::ReleaseButton { order, floor } => eprintln!("ReleaseButton not implemented"),
                            ElevatorCommand::SetStopButton { pressed } => eprintln!("SetStopButton not implemented"),
                            ElevatorCommand::SetObstruction { active } => eprintln!("SetObstruction not implemented"),
                            ElevatorCommand::SetMotor { direction } => eprintln!("SetMotor not implemented"),
                        }
                    }
                }
            }
        });
        command_tx
    }
}
