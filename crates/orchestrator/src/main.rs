use elevator_orchestrator::parser::FATTest;
use elevator_protocol::{
    ElevatorCommand, ElevatorState, Event, MotorDirection, Observation, OrderType,
};
use futures::future::try_join_all;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::{interval, timeout};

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

    pub fn spawn_actor(mut self, tx: mpsc::Sender<Observation>) -> mpsc::Sender<ElevatorCommand> {
        let (command_tx, mut command_rx) = mpsc::channel::<ElevatorCommand>(32);

        tokio::spawn(async move {
            let mut ticker = interval(Duration::from_millis(10));
            let mut prev_observation = Observation::new(self.id);

            loop {
                tokio::select! {
                    _ = ticker.tick() => {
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

fn spawn_test_executor(command_txs: Vec<mpsc::Sender<ElevatorCommand>>, test: FATTest) {
    tokio::spawn(async move {
        println!("Starting Test Setup");
        for setup_step in &test.setup {
            let connection = command_txs.get(setup_step.elevator).unwrap();
            connection
                .send(ElevatorCommand::PressButton {
                    order: OrderType::Cab,
                    floor: setup_step.target_floor,
                    hold: false,
                })
                .await
                .unwrap();
        }
    });
}

#[tokio::main]
async fn main() {
    let test = FATTest::new("CAB-NORMAL.yml").expect("Could not read test file");
    println!("{test:?}");

    let simulator_ips = fetch_ips().await;

    let mut elevator_connections = try_join_all(simulator_ips.iter().map(ElevatorConnection::new))
        .await
        .unwrap();

    elevator_connections.sort_by(|a, b| a.id.cmp(&b.id));

    println!("Connected to {:?}", elevator_connections);

    let (observation_tx, mut observation_rx) = mpsc::channel::<Observation>(100);

    let command_txs = elevator_connections
        .into_iter()
        .map(|c| c.spawn_actor(observation_tx.clone()))
        .collect();

    spawn_test_executor(command_txs, test);

    drop(observation_tx);

    while let Some(obs) = observation_rx.recv().await {
        println!(
            "Elevator: {} changed to {:?}, SEQ: {} - {:?}",
            obs.elevator, obs.state.floor, obs.seq, obs.unix_ms
        )
    }
}
