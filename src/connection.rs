use crate::CONFIG;
use crate::protocol::{
    ElevatorCommand, ElevatorId, ElevatorState, Event, Floor, MotorDirection, Observation,
    OrderType,
};
use crate::trace::TraceEntry;
use anyhow::{Context, Result};
use futures::StreamExt;
use futures::stream::FuturesUnordered;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::net::SocketAddrV4;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::time::{MissedTickBehavior, interval};

pub struct ElevatorHandle {
    pub id: ElevatorId,
    pub state_rx: watch::Receiver<ElevatorState>,
    pub command_tx: mpsc::Sender<ElevatorCommand>,
}

impl ElevatorHandle {
    /// Waits for a state satisfying the predicate.
    pub async fn wait_for_state(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool,
    ) -> Result<()> {
        tokio::time::timeout(timeout, self.state_rx.wait_for(predicate))
            .await
            .context("Timed out waiting for state")?
            .context("State channel closed")?;
        Ok(())
    }

    /// Waits for the next state *change* satisfying predicate.
    ///
    /// As opposed to [`ElevatorHandle::wait_for_state`], `wait_for_transition` ignores already-matching current values
    pub async fn wait_for_transition(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool,
    ) -> Result<()> {
        let mut was_matching = predicate(&self.state_rx.borrow_and_update());

        tokio::time::timeout(timeout, async {
            loop {
                self.state_rx.changed().await?;
                let matched = predicate(&self.state_rx.borrow_and_update());
                if matched && !was_matching {
                    return Ok::<_, watch::error::RecvError>(());
                }
                was_matching = matched;
            }
        })
        .await
        .context("timed out waiting for transition")?
        .context("state channel closed")
    }
}

pub trait ElevatorHandleMapExt {
    fn race_for(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> impl Future<Output = Result<ElevatorId>>;
}

impl<S: BuildHasher> ElevatorHandleMapExt for HashMap<ElevatorId, ElevatorHandle, S> {
    /// Returns the [`ElevatorId`] of the first elevator transition matching the predicate
    async fn race_for(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> Result<ElevatorId> {
        let mut wait_handles: FuturesUnordered<_> = self
            .iter_mut()
            .map(|(&id, handle)| async move {
                handle
                    .wait_for_transition(timeout, predicate)
                    .await
                    .map(|()| id)
            })
            .collect();

        // Wait only for the first future
        wait_handles.next().await.unwrap()
    }
}

#[derive(Debug)]
pub struct ElevatorConnection {
    stream: TcpStream,
    pub id: ElevatorId,
}

impl ElevatorConnection {
    pub async fn new(id: u8, addr: SocketAddrV4) -> std::io::Result<Self> {
        let stream = TcpStream::connect(addr).await?;
        stream.set_nodelay(true)?;
        Ok(Self {
            id: ElevatorId(id),
            stream,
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
    async fn get_floor(&mut self) -> Option<Floor> {
        let request: [u8; 4] = [7, 0, 0, 0];
        let response = self.request_state(&request).await;

        if response[1] == 1 {
            Some(Floor(response[2]))
        } else {
            None
        }
    }

    /// Query if the stop light is on
    async fn get_stop_lamp(&mut self) -> bool {
        let request: [u8; 4] = [18, 0, 0, 0];
        let response = self.request_state(&request).await;
        response[1] != 0
    }

    /// Query the floor indicator lamp (None if inactive)
    async fn get_floor_lamp(&mut self) -> Option<Floor> {
        let request: [u8; 4] = [11, 0, 0, 0];
        let response = self.request_state(&request).await;

        if response[1] == 1 {
            Some(Floor(response[2]))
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

    /// Query the client connected status
    async fn get_client_connected(&mut self) -> bool {
        let request: [u8; 4] = [19, 0, 0, 0];
        let response = self.request_state(&request).await;
        response[1] != 0
    }

    // ------------- Commands -----------------

    fn send_order(&mut self, order: OrderType, floor: Floor) {
        let request: [u8; 4] = [10, order as u8, floor.into(), 0];
        // Fire and forget
        self.stream.try_write(&request).unwrap();
    }

    fn set_obstruction(&mut self, active: bool) {
        let request = [17, active as u8, 0, 0];
        self.stream.try_write(&request).unwrap();
    }

    fn set_motor(&mut self, enabled: bool) {
        let request = [15, !enabled as u8, 0, 0];
        self.stream.try_write(&request).unwrap();
    }

    fn set_stop_button(&mut self, pressed: bool) {
        let request = [20, pressed.into(), 0, 0];
        self.stream.try_write(&request).unwrap();
    }

    // ----------------------------------------

    /// Build full elevator state
    async fn build_state(&mut self) -> ElevatorState {
        // Done synchronously as async performance gain is negligible
        // and not possible due to  mutable reference to self in getters without a mutex,
        // which reduces to sequential calling anyway without synchronization overhead
        let floor = self.get_floor().await;
        let stop_light = self.get_stop_lamp().await;
        let floor_indicator = self.get_floor_lamp().await;
        let door_light = self.get_door_open().await;
        let out_of_bounds = self.get_out_of_bounds().await;
        let direction = self.get_motor_direction().await;
        let client_connected = self.get_client_connected().await;

        let mut lights: Vec<[bool; 3]> = Vec::with_capacity(CONFIG.num_floors);

        for floor in 0..CONFIG.num_floors {
            let mut floor_lights = [false; OrderType::ALL.len()];
            for (i, &order) in OrderType::ALL.iter().enumerate() {
                floor_lights[i] = self.get_order_lamp(order, floor as u8).await;
            }
            lights.push(floor_lights);
        }

        ElevatorState {
            num_floors: CONFIG.num_floors,
            out_of_bounds,
            floor,
            direction,
            floor_indicator,
            door_light,
            lights,
            stop_light,
            client_connected,
        }
    }

    pub async fn spawn_actor(mut self, tx: mpsc::Sender<TraceEntry>) -> ElevatorHandle {
        let id = self.id;
        let (command_tx, mut command_rx) = mpsc::channel::<ElevatorCommand>(32);

        let current_state = self.build_state().await;
        let (state_tx, state_rx) = watch::channel(current_state);

        tokio::spawn(async move {
            let mut ticker = interval(Duration::from_millis(10));
            // Skip missed ticks rather than bursting to catch up
            ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

            let current_state = self.build_state().await;
            let mut prev_observation =
                Observation::new(self.id).increment(&current_state, Event::StartUp);
            if tx
                .send(TraceEntry::Observation(prev_observation.clone()))
                .await
                .is_err()
            {
                return;
            }

            'actor: loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        let current_state = self.build_state().await;

                        state_tx.send_if_modified(|s| {
                            if *s == current_state {
                                return false;
                            }
                            *s = current_state.clone();
                            true
                        });

                        let events = prev_observation.state.diff_event(&current_state);

                        if events.is_empty() {
                            // Sanity check to ensure that the diff covers all cases
                            if current_state != prev_observation.state {
                                println!("\x1b[31mThe states differ but emitted no events!\x1b[0m");
                            }
                            continue;
                        }

                        for event in events {
                            prev_observation = prev_observation.increment(&current_state, event);
                            if tx.send(TraceEntry::Observation(prev_observation.clone())).await.is_err() {
                                // Break the outer loop
                                break 'actor;
                            }
                        }
                    }

                    Some(command) = command_rx.recv() => {
                        match command {
                            ElevatorCommand::PressButton { order, floor, ..} => self.send_order(order, floor),
                            ElevatorCommand::ReleaseButton { .. } => eprintln!("ReleaseButton not implemented"),
                            ElevatorCommand::SetStopButton { pressed } => self.set_stop_button(pressed),
                            ElevatorCommand::SetObstruction { active } => self.set_obstruction(active),
                            ElevatorCommand::SetMotor { enabled } => self.set_motor(enabled),
                        }
                    }
                }
            }
        });

        ElevatorHandle {
            id,
            state_rx,
            command_tx,
        }
    }
}
