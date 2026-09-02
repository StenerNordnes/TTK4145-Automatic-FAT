use crate::elevator::handle::ElevatorHandle;
use crate::protocol::{ElevatorId, ElevatorState};
use anyhow::Result;
use futures::StreamExt;
use futures::stream::FuturesUnordered;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::time::Duration;

pub trait ElevatorHandleMapExt {
    fn race_for(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> impl Future<Output = Result<ElevatorId>>;
}

impl<S: BuildHasher> ElevatorHandleMapExt for HashMap<ElevatorId, ElevatorHandle, S> {
    /// Returns the [`ElevatorId`] of the first elevator transition matching the predicate
    async fn race_for(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&ElevatorState) -> bool + Copy,
    ) -> Result<ElevatorId> {
        let mut wait_handles: FuturesUnordered<_> = self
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
}
