use elevator_orchestrator::config::CONFIG;
use elevator_orchestrator::elevator::{ElevatorConnection, ElevatorHandle};
use elevator_orchestrator::fat::FATTest;
use elevator_orchestrator::harness::Harness;
use elevator_orchestrator::network::ElevatorNetwork;
use elevator_orchestrator::protocol::ElevatorId;
use elevator_orchestrator::trace::Tracer;
use futures::future::{join_all, try_join_all};
use std::collections::HashMap;

#[tokio::main]
async fn main() {
    let test = FATTest::new("MOCK-ALL-ACTIONS.yml").expect("Could not read test file");

    let mut tracer = Tracer::new();

    let elevator_connections = try_join_all(
        CONFIG
            .simulator_ips
            .iter()
            .enumerate()
            .map(ElevatorConnection::new),
    )
    .await
    .unwrap();

    let fleet = join_all(
        elevator_connections
            .into_iter()
            .map(|c| c.spawn_actor(tracer.get_sender())),
    )
    .await
    .into_iter()
    .map(|h| (h.id, h))
    .collect::<HashMap<ElevatorId, ElevatorHandle>>();

    tracer.spawn_logger();

    let network = ElevatorNetwork::new(&CONFIG.compose_project).await.unwrap();

    let mut harness = Harness {
        fleet: fleet.into(),
        network,
        tracer,
    };

    test.run(&mut harness).await.unwrap();
}
