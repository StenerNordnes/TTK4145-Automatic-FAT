use crate::protocol::{ElevatorCommand, ElevatorId, ElevatorState};
use anyhow::{Context, Result};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

pub struct ElevatorHandle {
    pub id: ElevatorId,
    pub state_rx: watch::Receiver<ElevatorState>,
    pub command_tx: mpsc::Sender<ElevatorCommand>,
}

impl ElevatorHandle {
    /// Waits for a state satisfying the predicate.
    pub async fn wait_for_state(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool,
    ) -> Result<()> {
        tokio::time::timeout(timeout, self.state_rx.wait_for(predicate))
            .await
            .context("Timed out waiting for state")?
            .context("State channel closed")?;
        Ok(())
    }

    /// Waits for the next state *change* satisfying predicate.
    ///
    /// As opposed to [`ElevatorHandle::wait_for_state`], `wait_for_transition` ignores already-matching current values
    pub async fn wait_for_transition(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool,
    ) -> Result<()> {
        let mut was_matching = predicate(&self.state_rx.borrow_and_update());

        tokio::time::timeout(timeout, async {
            loop {
                self.state_rx.changed().await?;
                let matched = predicate(&self.state_rx.borrow_and_update());
                if matched && !was_matching {
                    return Ok::<_, watch::error::RecvError>(());
                }
                was_matching = matched;
            }
        })
        .await
        .context("timed out waiting for transition")?
        .context("state channel closed")
    }
}
