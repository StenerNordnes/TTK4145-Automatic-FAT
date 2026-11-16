use crate::{
    config::CONFIG,
    elevator::Fleet,
    fat::ElevatorRef,
    network::ElevatorNetwork,
    protocol::{ElevatorCommand, ElevatorId},
    trace::{OrchestratorEvent, Tracer},
};
use anyhow::{Result, anyhow};
use futures::{StreamExt, future::try_join_all, stream::FuturesUnordered};
use rand::{SeedableRng, rngs::StdRng};
use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug)]
pub struct Harness {
    /// newtype over `HashMap<ElevatorId, ElevatorHandle>`
    pub fleet: Fleet,
    pub network: ElevatorNetwork,
    pub tracer: Tracer,
    pub rng: StdRng,
    /// Seed used with this harness
    pub seed: u64,
    /// Map of runtime variables to their captured [`ElevatorId`]
    variable_bindings: HashMap<String, ElevatorId>,
    /// Map of runtime timestamps
    time_bindings: HashMap<String, u128>,
}

impl Harness {
    #[must_use]
    pub fn new(fleet: Fleet, network: ElevatorNetwork, tracer: Tracer) -> Self {
        let seed = CONFIG.seed.unwrap_or_else(rand::random);

        Self {
            fleet,
            network,
            tracer,
            variable_bindings: HashMap::new(),
            time_bindings: HashMap::new(),
            seed,
            rng: StdRng::seed_from_u64(seed),
        }
    }

    pub fn reset_rng(&mut self, repetition: usize) {
        let repetition: u64 = repetition.try_into().unwrap();
        let base_seed = CONFIG.seed.unwrap_or_else(rand::random);
        self.seed = base_seed.wrapping_add(repetition);
        self.rng = StdRng::seed_from_u64(self.seed);
    }

    /// Restart elevators with clean slate
    pub async fn teardown(&self) -> Result<()> {
        let ids = self.fleet.get_elevators();

        self.network.clear_expected_down().await;

        let restart_handles = ids.iter().map(async |id| {
            self.fleet
                .send_command(id, ElevatorCommand::ReloadConfig)
                .await?;
            self.network.set_connected(id, true).await?;
            self.network.restart_elevator(id).await
        });

        try_join_all(restart_handles).await?;

        self.network.set_packet_loss_all(0).await?;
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

    pub fn clear_bindings(&mut self) {
        self.time_bindings.clear();
        self.variable_bindings.clear();
    }

    /// Listens for elevator error states and returns upon unrecoverable error state
    pub fn monitor_faults(&self) -> impl Future<Output = anyhow::Error> + use<> {
        let fleet = self.fleet.clone();
        let network = self.network.clone();
        let trace_tx = self.tracer.get_sender();

        async move {
            let mut watchers: FuturesUnordered<_> = fleet
                .into_iter()
                .map(|(id, mut handle)| {
                    let network = network.clone();
                    let trace_tx = trace_tx.clone();
                    let mut was_connected = true;

                    async move {
                        let mut respawns = 0;
                        loop {
                            let (out_of_bounds, connected) = {
                                let s = handle.state_rx.borrow_and_update();
                                (s.out_of_bounds, s.client_connected)
                            };

                            if out_of_bounds {
                                return anyhow!("Elevator {id:?} drove out of bounds");
                            }

                            if was_connected && !connected && !network.is_expected_down(&id).await {
                                respawns += 1;
                                if respawns > CONFIG.max_retries {
                                    return anyhow!("Elevator {id:?} crashed {respawns} times");
                                }
                                if let Err(e) = network.set_elevator_alive(&id, true).await {
                                    return e;
                                }

                                let respawn_event = OrchestratorEvent::Respawn {
                                    attempt: respawns,
                                    elevator: id,
                                };

                                if trace_tx.send(respawn_event.into()).is_err() {
                                    return anyhow!("Trace channel closed");
                                }
                            }
                            was_connected = connected;

                            if handle.state_rx.changed().await.is_err() {
                                return anyhow!("Elevator {id:?} state channel closed");
                            }
                        }
                    }
                })
                .collect();

            watchers.next().await.unwrap()
        }
    }
}
