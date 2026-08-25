use elevator_protocol::{Observation, OrderType};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast::{self, error::RecvError};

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

#[derive(Debug, Clone, Copy)]
pub enum OrchestratorEvent {
    TestStart,
    TestEnd,
    SetupComplete,
    OrderInjected {
        elevator: usize,
        order: OrderType,
        floor: u8,
    },
}

pub async fn trace_logger(mut trace_rx: broadcast::Receiver<TraceEntry>) {
    loop {
        match trace_rx.recv().await {
            Ok(TraceEntry::Orchestrator { unix_ms, event }) => println!("{event:?} - {unix_ms}"),
            Ok(TraceEntry::Observation(obs)) => println!(
                "Elevator - {}; Event - {:?} - unix: {:?}",
                obs.elevator, obs.event, obs.unix_us
            ),
            Err(RecvError::Lagged(n)) => eprintln!("\x1b[31mtrace gap: {n} entries dropped\x1b[0m"),
            Err(RecvError::Closed) => break,
        }
    }
}
