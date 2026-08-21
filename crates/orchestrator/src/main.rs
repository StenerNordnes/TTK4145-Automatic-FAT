use elevator_protocol::{Button, ElevatorState, Event, MotorDirection, Observation};
use futures::future::try_join_all;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::{interval, timeout};

use elevator_orchestrator::parser::FATTest;

#[derive(Debug)]
struct ElevatorConnection {
    stream: TcpStream,
    id: u8,
}

impl ElevatorConnection {
    pub async fn new(target_address: &SocketAddrV4) -> std::io::Result<Self> {
        let stream = TcpStream::connect(target_address).await?;

        Ok(Self {
            stream,
            // Last octet in the ip specifies the ID
            id: target_address.ip().octets()[3],
        })
    }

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
    async fn get_order_button(&mut self, button_type: Button, floor: u8) -> bool {
        let request: [u8; 4] = [6, button_type as u8, floor, 0];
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
    async fn get_order_lamp(&mut self, button_type: Button, floor: u8) -> bool {
        let request: [u8; 4] = [13, button_type as u8, floor, 0];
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

    async fn build_state(&mut self) -> ElevatorState {
        let floor = self.get_floor().await;
        let stop_button = self.get_stop_button().await;
        let obstruction = self.get_obstruction().await;
        let floor_indicator = self.get_floor_lamp().await;
        let door_light = self.get_door_open().await;
        let out_of_bounds = self.get_out_of_bounds().await;
        let direction = self.get_motor_direction().await;

        ElevatorState {
            out_of_bounds,
            floor,
            direction,
            obstruction,
            floor_indicator,
            stop_button,
            door_light,
            ..Default::default()
        }
    }

    pub fn spawn_state_listener(mut self, tx: mpsc::Sender<Observation>) {
        tokio::spawn(async move {
            let mut ticker = interval(Duration::from_millis(10));
            let mut prev_observation = Observation::new(self.id);

            loop {
                ticker.tick().await;

                let current_state = self.build_state().await;

                if current_state == prev_observation.state {
                    continue;
                }

                let new_observation = prev_observation.increment(current_state, Event::Snapshot);
                prev_observation = new_observation.clone();

                if tx.send(new_observation).await.is_err() {
                    break;
                }
            }
        });
    }
}

async fn fetch_ips() -> Vec<SocketAddrV4> {
    let target_port = 12346;
    let scan_timeout = Duration::from_millis(500);
    let mut tasks = vec![];

    for i in 1..=16 {
        let ip = Ipv4Addr::new(172, 28, 0, i);
        let socket_addr = SocketAddrV4::new(ip, target_port);

        let task = tokio::spawn(async move {
            match timeout(scan_timeout, TcpStream::connect(socket_addr)).await {
                Ok(Ok(_stream)) => Some(socket_addr),
                _ => None,
            }
        });
        tasks.push(task);
    }

    let mut open_ips: Vec<SocketAddrV4> = Vec::new();

    // Await all tasks and extract the successful IPs
    for task in tasks {
        if let Ok(Some(ip)) = task.await {
            open_ips.push(ip);
        }
    }

    println!("\nExtracted {} open IPs: {:?}", open_ips.len(), open_ips);

    open_ips
}

#[tokio::main]
async fn main() {
    let test = FATTest::new("CAB-NORMAL.yml").expect("Could not read test file");
    println!("{test:?}");

    let simulator_ips = fetch_ips().await;

    let elevator_connections = try_join_all(simulator_ips.iter().map(ElevatorConnection::new))
        .await
        .unwrap();

    println!("Connected to {:?}", elevator_connections);

    let (event_tx, mut event_rx) = mpsc::channel::<Observation>(100);

    for connection in elevator_connections {
        connection.spawn_state_listener(event_tx.clone());
    }
    drop(event_tx);

    while let Some(obs) = event_rx.recv().await {
        println!(
            "Elevator: {} changed to {:?}, SEQ: {} - {:?}",
            obs.elevator, obs.state.floor, obs.seq, obs.unix_ms
        )
    }
}
