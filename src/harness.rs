use crate::{elevator::Fleet, network::ElevatorNetwork, trace::Tracer};

pub struct Harness {
    /// newtype over `HashMap<ElevatorId, ElevatorHandle>`
    pub fleet: Fleet,
    pub network: ElevatorNetwork,
    pub tracer: Tracer,
}
