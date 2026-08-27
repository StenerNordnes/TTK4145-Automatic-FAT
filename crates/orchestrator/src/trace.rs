use elevator_protocol::{ElevatorState, Observation, OrderType};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::{
    sync::broadcast::{self, error::RecvError},
    time::error::Elapsed,
};

#[derive(Debug, Clone)]
pub enum TraceEntry {
    Observation(Observation),
    Orchestrator {
        unix_ms: u128,
        event: OrchestratorEvent,
    },
}

impl From<OrchestratorEvent> for TraceEntry {
    fn from(event: OrchestratorEvent) -> Self {
        let unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            // as millis was not granular enough to differentiate between fast
            // orchestrator events
            .as_micros();

        Self::Orchestrator { unix_ms, event }
    }
}

pub trait RecieverExt {
    fn wait_for_state<F>(
        &mut self,
        elevator_id: u8,
        timeout: Duration,
        predicate: F,
    ) -> impl Future<Output = Result<bool, Elapsed>> + Send
    where
        F: Fn(&ElevatorState) -> bool + Send;
}

impl RecieverExt for broadcast::Receiver<TraceEntry> {
    fn wait_for_state<F>(
        &mut self,
        elevator_id: u8,
        timeout: Duration,
        predicate: F,
    ) -> impl Future<Output = Result<bool, Elapsed>> + Send
    where
        F: Fn(&ElevatorState) -> bool + Send,
    {
        tokio::time::timeout(timeout, async move {
            loop {
                if let Ok(TraceEntry::Observation(obs)) = self.recv().await
                    && obs.elevator_id == elevator_id
                    && predicate(&obs.state)
                {
                    return true;
                }
            }
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub enum OrchestratorEvent {
    /// Start of the FAT execution
    Start,
    /// End of the FAT execution
    End,
    /// End of the test steps
    TestComplete,
    /// End of the setup. Marks the start of the test steps execution
    SetupComplete,
    Wait,
    OrderInjected {
        elevator: usize,
        order: OrderType,
        floor: u8,
    },
    /// The motor was either enabled or disabled
    MotorSet {
        enabled: bool,
    },
    ObstructionSet {
        active: bool,
    },
}

pub async fn trace_logger(mut trace_rx: broadcast::Receiver<TraceEntry>) {
    loop {
        match trace_rx.recv().await {
            Ok(TraceEntry::Orchestrator { unix_ms, event }) => println!("{event:?} - {unix_ms}"),
            Ok(TraceEntry::Observation(obs)) => println!(
                "Elevator - {}; Event - {:?} - unix: {:?}",
                obs.elevator_id, obs.event, obs.unix_us
            ),
            Err(RecvError::Lagged(n)) => eprintln!("\x1b[31mtrace gap: {n} entries dropped\x1b[0m"),
            Err(RecvError::Closed) => break,
        }
    }
}
