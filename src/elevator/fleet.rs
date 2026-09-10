use crate::elevator::handle::ElevatorHandle;
use crate::protocol::{ElevatorCommand, ElevatorId, ElevatorState};
use anyhow::Result;
use futures::StreamExt;
use futures::future::try_join_all;
use futures::stream::FuturesUnordered;
use std::collections::HashMap;
use std::time::Duration;

#[derive(Debug)]
pub struct Fleet(HashMap<ElevatorId, ElevatorHandle>);

impl From<HashMap<ElevatorId, ElevatorHandle>> for Fleet {
    fn from(value: HashMap<ElevatorId, ElevatorHandle>) -> Self {
        Self(value)
    }
}

impl Fleet {
    #[must_use]
    pub fn get_elevators(&self) -> Vec<ElevatorId> {
        self.0.keys().copied().collect()
    }

    /// Returns the [`ElevatorId`] of the first elevator transition matching the predicate
    pub async fn race_for(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> Result<ElevatorId> {
        let mut wait_handles: FuturesUnordered<_> = self
            .0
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

    /// Wait until all elevators match the predicate
    pub async fn join_all(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> Result<()> {
        let wait_handles = self
            .0
            .values_mut()
            .map(|handle| handle.wait_for_state(timeout, predicate));

        try_join_all(wait_handles).await?;
        Ok(())
    }

    /// Wait for the specified elevators state to match the predicate
    pub async fn wait_for_elevator(
        &mut self,
        timeout: Duration,
        id: &ElevatorId,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> Result<()> {
        let handle = self.0.get_mut(id).unwrap();
        handle.wait_for_state(timeout, predicate).await
    }

    /// Send a command to a specific elevator
    pub async fn send_command(&self, id: &ElevatorId, command: ElevatorCommand) -> Result<()> {
        let connection = self.0.get(id).unwrap();
        connection.command_tx.send(command).await?;
        Ok(())
    }
}
