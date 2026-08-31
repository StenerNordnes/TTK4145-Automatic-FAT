use crate::parser::WaitCondition;
use elevator_protocol::{ElevatorId, Floor, Observation, OrderType};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrchestratorEvent {
    /// Start of the FAT execution
    Start(String),
    /// End of the FAT execution
    End,
    /// End of the test steps
    TestComplete,
    /// End of the setup. Marks the start of the test steps execution
    SetupComplete,
    Wait,
    NetworkConnectionSet {
        elevator: ElevatorId,
        connected: bool,
    },
    PacketLossSet {
        percent: u8,
    },
    WaitFor(WaitCondition),
    OrderInjected {
        elevator_id: ElevatorId,
        order: OrderType,
        floor: Floor,
    },
    /// The motor was either enabled or disabled
    MotorSet {
        elevator: ElevatorId,
        enabled: bool,
    },
    ObstructionSet {
        active: bool,
    },
    StopButtonSet {
        pressed: bool,
    },
    SetAlive(bool),
}

pub fn trace_logger(mut trace_rx: mpsc::Receiver<TraceEntry>) {
    tokio::spawn(async move {
        loop {
            match trace_rx.recv().await {
                Some(TraceEntry::Orchestrator { unix_ms, event }) => {
                    println!("{event:?} - {unix_ms}")
                }
                Some(TraceEntry::Observation(obs)) => println!(
                    "Elevator - {:?}; Event - {:?} - unix: {:?}",
                    obs.elevator_id, obs.event, obs.unix_us
                ),
                None => {
                    break;
                }
            }
        }
    });
}
