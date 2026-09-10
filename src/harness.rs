use crate::{
    elevator::Fleet,
    fat::ElevatorRef,
    network::ElevatorNetwork,
    protocol::{ElevatorCommand, ElevatorId},
    trace::Tracer,
};
use anyhow::{Result, anyhow};
use futures::future::try_join_all;
use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};

pub struct Harness {
    /// newtype over `HashMap<ElevatorId, ElevatorHandle>`
    pub fleet: Fleet,
    pub network: ElevatorNetwork,
    pub tracer: Tracer,
    /// Map of runtime variables to their captured [`ElevatorId`]
    variable_bindings: HashMap<String, ElevatorId>,
    /// Map of runtime timestamps
    time_bindings: HashMap<String, u128>,
}

impl Harness {
    #[must_use]
    pub fn new(fleet: Fleet, network: ElevatorNetwork, tracer: Tracer) -> Self {
        Self {
            fleet,
            network,
            tracer,
            variable_bindings: HashMap::new(),
            time_bindings: HashMap::new(),
        }
    }

    /// Restart elevators with clean slate
    pub async fn teardown(&self) -> Result<()> {
        let ids = self.fleet.get_elevators();

        let restart_handles = ids.iter().map(async |id| {
            self.fleet
                .send_command(id, ElevatorCommand::ReloadConfig)
                .await?;
            self.network.set_connected(id, true).await?;
            self.network.restart_elevator(id).await
        });

        try_join_all(restart_handles).await?;

        self.network.set_packet_loss(0).await?;
        Ok(())
    }

    /// Bind the [`ElevatorRef`] to the resolved [`ElevatorId`]
    pub fn bind_variable(&mut self, reference: &ElevatorRef, id: ElevatorId) {
        if let ElevatorRef::Variable(var) = reference {
            self.variable_bindings.insert(var.clone(), id);
        }
    }

    /// Resolve an [`ElevatorRef`] to its specific [`ElevatorId`]
    pub fn resolve_variable(&self, reference: &ElevatorRef) -> Result<ElevatorId> {
        match reference {
            ElevatorRef::Index(elevator_id) => Ok(*elevator_id),
            ElevatorRef::Variable(var) => self
                .variable_bindings
                .get(var)
                .copied()
                .ok_or_else(|| anyhow!("Elevator reference {reference:?} is invalid")),
        }
    }

    /// Bind a string name to current timestamp
    pub fn bind_time(&mut self, name: &Option<String>) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros();

        if let Some(var) = name {
            self.time_bindings.insert(var.clone(), now);
        }
    }

    /// Resolve the timestamp bound to `name`
    pub fn resolve_time(&self, name: &String) -> Result<u128> {
        self.time_bindings
            .get(name)
            .copied()
            .ok_or_else(|| anyhow!("Time reference {name:?} is invalid"))
    }
}
