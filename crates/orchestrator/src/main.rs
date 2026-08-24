use elevator_orchestrator::parser::FATTest;
use elevator_orchestrator::trace::{self, OrchestratorEvent, TraceEntry};
use elevator_orchestrator::{SIMULATOR_IPS, connection::ElevatorConnection};
use elevator_protocol::{ElevatorCommand, OrderType};
use futures::future::try_join_all;
use std::net::SocketAddrV4;
use tokio::sync::{broadcast, mpsc};

fn spawn_test_executor(
    test: FATTest,
    command_txs: Vec<mpsc::Sender<ElevatorCommand>>,
    trace_tx: broadcast::Sender<TraceEntry>,
) {
    tokio::spawn(async move {
        trace_tx.send(OrchestratorEvent::TestStart.into()).unwrap();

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

        trace_tx
            .send(OrchestratorEvent::SetupComplete.into())
            .unwrap()
    });
}

#[tokio::main]
async fn main() {
    let test = FATTest::new("CAB-NORMAL.yml").expect("Could not read test file");
    println!("{test:?}");

    let simulator_ips = SIMULATOR_IPS
        .split(",")
        .map(|ip| ip.parse::<SocketAddrV4>().unwrap());

    let mut elevator_connections = try_join_all(simulator_ips.map(ElevatorConnection::new))
        .await
        .unwrap();

    // Ensure elevators are in ascending order and can be indexed properly
    elevator_connections.sort_by(|a, b| a.id.cmp(&b.id));

    let (trace_tx, trace_rx) = broadcast::channel::<TraceEntry>(100);

    let command_txs = elevator_connections
        .into_iter()
        .map(|c| c.spawn_actor(trace_tx.clone()))
        .collect();

    spawn_test_executor(test, command_txs, trace_tx);

    trace::trace_logger(trace_rx).await;
}
