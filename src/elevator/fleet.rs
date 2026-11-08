use crate::elevator::handle::ElevatorHandle;
use crate::protocol::{ElevatorCommand, ElevatorId, ElevatorState};
use anyhow::{Context, Result};
use futures::StreamExt;
use futures::future::try_join_all;
use futures::stream::FuturesUnordered;
use std::collections::{HashMap, hash_map};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Fleet(HashMap<ElevatorId, ElevatorHandle>);

impl Fleet {
    #[must_use]
    pub fn get_elevators(&self) -> Vec<ElevatorId> {
        self.0.keys().copied().collect()
    }

    /// Returns the [`ElevatorId`] of the first elevator transition matching the predicate
    ///
    /// Edge-triggered, so matches only on the next transition after waiting
    pub async fn race_for_transition(
        &self,
        timeout: Duration,
        exclude: Option<ElevatorId>,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> Result<ElevatorId> {
        let mut wait_handles: FuturesUnordered<_> = self
            .0
            .iter()
            .filter(|(id, _)| Some(**id) != exclude)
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

    /// Returns the [`ElevatorId`] of the first elevator matching the predicate.
    ///
    /// Level-triggered, so matches on existing state before waiting
    pub async fn race_for_state(
        &self,
        timeout: Duration,
        exclude: Option<ElevatorId>,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> Result<ElevatorId> {
        let mut wait_handles: FuturesUnordered<_> = self
            .0
            .iter()
            .filter(|(id, _)| Some(**id) != exclude)
            .map(|(&id, handle)| async move {
                handle.wait_for_state(timeout, predicate).await.map(|()| id)
            })
            .collect();

        // Wait only for the first future
        wait_handles.next().await.unwrap()
    }

    /// Wait until all elevators match the predicate
    pub async fn join_all(
        &self,
        timeout: Duration,
        exclude: Option<ElevatorId>,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> Result<()> {
        let wait_handles = self
            .0
            .iter()
            .filter(|(id, _)| Some(**id) != exclude)
            .map(|(_, handle)| handle.wait_for_state(timeout, predicate));

        try_join_all(wait_handles).await?;
        Ok(())
    }

    /// Wait for the specified elevators state to match the predicate
    pub async fn wait_for_elevator(
        &self,
        timeout: Duration,
        id: &ElevatorId,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> Result<()> {
        let handle = self
            .0
            .get(id)
            .with_context(|| format!("elevator {id} does not exist"))?;
        handle.wait_for_state(timeout, predicate).await
    }

    /// Send a command to a specific elevator
    pub async fn send_command(&self, id: &ElevatorId, command: ElevatorCommand) -> Result<()> {
        let connection = self
            .0
            .get(id)
            .with_context(|| format!("elevator {id} does not exist"))?;
        connection.command_tx.send(command).await?;
        Ok(())
    }
}

impl From<HashMap<ElevatorId, ElevatorHandle>> for Fleet {
    fn from(value: HashMap<ElevatorId, ElevatorHandle>) -> Self {
        Self(value)
    }
}

impl IntoIterator for Fleet {
    type Item = (ElevatorId, ElevatorHandle);

    type IntoIter = hash_map::IntoIter<ElevatorId, ElevatorHandle>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}
