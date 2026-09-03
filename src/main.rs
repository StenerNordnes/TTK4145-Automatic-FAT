use anyhow::Result;
use elevator_orchestrator::config::CONFIG;
use elevator_orchestrator::elevator::{ElevatorConnection, ElevatorHandle};
use elevator_orchestrator::harness::Harness;
use elevator_orchestrator::network::ElevatorNetwork;
use elevator_orchestrator::protocol::ElevatorId;
use elevator_orchestrator::runner::run_all;
use elevator_orchestrator::trace::Tracer;
use futures::future::{join_all, try_join_all};
use std::collections::HashMap;

#[tokio::main]
async fn main() -> Result<()> {
    // Connect to elevator simulators
    let elevator_connections = try_join_all(
        CONFIG
            .simulator_ips
            .iter()
            .enumerate()
            .map(ElevatorConnection::new),
    )
    .await
    .unwrap();

    let mut tracer = Tracer::new();

    // Spawn elevator actors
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

    run_all(&mut harness).await
}
