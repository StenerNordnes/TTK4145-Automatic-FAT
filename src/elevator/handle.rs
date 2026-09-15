use crate::protocol::{ElevatorCommand, ElevatorId, ElevatorState};
use anyhow::{Context, Result};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

#[derive(Debug, Clone)]
pub struct ElevatorHandle {
    pub id: ElevatorId,
    /// Elevator state watch receiver
    pub state_rx: watch::Receiver<ElevatorState>,
    /// Elevator command channel
    pub command_tx: mpsc::Sender<ElevatorCommand>,
}

impl ElevatorHandle {
    /// Waits for a state satisfying the predicate.
    pub async fn wait_for_state(
        &self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool,
    ) -> Result<()> {
        let mut rx = self.state_rx.clone();
        tokio::time::timeout(timeout, rx.wait_for(predicate))
            .await
            .context("Timed out waiting for state")?
            .context("State channel closed")?;
        Ok(())
    }

    /// Waits for the next state *change* satisfying predicate.
    ///
    /// As opposed to [`ElevatorHandle::wait_for_state`], `wait_for_transition` ignores already-matching current values
    pub async fn wait_for_transition(
        &self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool,
    ) -> Result<()> {
        let mut rx = self.state_rx.clone();
        let mut was_matching = predicate(&rx.borrow_and_update());

        tokio::time::timeout(timeout, async {
            loop {
                rx.changed().await?;
                let matched = predicate(&rx.borrow_and_update());
                if matched && !was_matching {
                    return Ok::<_, watch::error::RecvError>(());
                }
                was_matching = matched;
            }
        })
        .await?
        .context("state channel closed")
    }
}
