use crate::{
    fat::{ElevatorRef, WaitCondition},
    protocol::{ElevatorId, Floor, Observation, OrderType},
};
use anyhow::{Context, Result, anyhow};
use chrono::{Local, TimeZone};
use serde::{Deserialize, Serialize};
use std::{
    fmt::Display,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TraceEntry {
    Observation(Observation),
    Orchestrator {
        unix_us: u128,
        event: OrchestratorEvent,
    },
}

impl TraceEntry {
    #[must_use]
    pub fn timestamp(&self) -> u128 {
        match self {
            TraceEntry::Observation(Observation { unix_us, .. })
            | TraceEntry::Orchestrator { unix_us, .. } => *unix_us,
        }
    }
}

impl From<OrchestratorEvent> for TraceEntry {
    fn from(event: OrchestratorEvent) -> Self {
        let unix_us = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            // as_millis was not granular enough to differentiate between fast
            // orchestrator events
            .as_micros();

        Self::Orchestrator { unix_us, event }
    }
}

impl Display for TraceEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TraceEntry::Orchestrator { unix_us, event } => {
                let timestamp = Local
                    .timestamp_micros(*unix_us as i64)
                    .single()
                    .map_or_else(
                        || unix_us.to_string(),
                        |time| time.format("%H:%M:%S%.3f").to_string(),
                    );

                write!(f, "{timestamp} - {event}")
            }
            TraceEntry::Observation(obs) => {
                write!(f, "{} - {:?}", obs.unix_us, obs.event)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrchestratorEvent {
    /// Start of the FAT execution
    Start(String),
    /// End of the FAT execution
    End,
    /// End of the test steps
    TestComplete,
    /// End of the setup. Marks the start of the test steps execution
    SetupComplete,
    Wait {
        seconds: u64,
    },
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
        attempt: u32,
    },
    /// The motor was either enabled or disabled
    MotorSet {
        elevator: ElevatorId,
        enabled: bool,
    },
    ObstructionSet {
        elevator: ElevatorId,
        active: bool,
    },
    StopButtonSet {
        elevator: ElevatorId,
        pressed: bool,
    },
    SetAlive {
        elevator: ElevatorId,
        alive: bool,
    },
    /// Event where the `name` is captured as value `elevator`
    Captured {
        name: ElevatorRef,
        elevator: ElevatorId,
    },
    TearDown(String),
    OrderUnconfirmed {
        elevator_id: ElevatorId,
        order: OrderType,
        floor: Floor,
    },
    Respawn {
        attempt: u32,
        elevator: ElevatorId,
    },
}

impl Display for OrchestratorEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OrchestratorEvent::Start(name) => write!(
                f,
                "------------------ Start test: {name} -----------------------"
            ),
            OrchestratorEvent::End => write!(f, "End test"),
            OrchestratorEvent::TestComplete => write!(f, "Test Complete"),
            OrchestratorEvent::SetupComplete => write!(f, "Setup Complete"),
            OrchestratorEvent::Wait { seconds } => write!(f, "Waiting for {seconds} seconds"),
            OrchestratorEvent::NetworkConnectionSet {
                elevator,
                connected,
            } => {
                if *connected {
                    write!(f, "Connected {elevator} to the network")
                } else {
                    write!(f, "Disconnected {elevator} from the network")
                }
            }
            OrchestratorEvent::PacketLossSet { percent } => {
                write!(f, "Set packet loss to {percent}%")
            }
            OrchestratorEvent::WaitFor(wait_condition) => write!(f, "{wait_condition}"),
            OrchestratorEvent::OrderInjected {
                elevator_id,
                order,
                floor,
                attempt,
            } => write!(
                f,
                "{attempt} - Injected Order: Elevator: {elevator_id}  Order: {order:?}  Floor: {floor}"
            ),
            OrchestratorEvent::MotorSet { elevator, enabled } => {
                let on_text = if *enabled { "ON" } else { "OFF" };
                write!(f, "Turned {on_text} motor - {elevator}")
            }
            OrchestratorEvent::ObstructionSet { elevator, active } => {
                let on_text = if *active { "ON" } else { "OFF" };
                write!(f, "Obstruction {on_text} - {elevator}")
            }
            OrchestratorEvent::StopButtonSet { elevator, pressed } => {
                let on_text = if *pressed { "ACTIVE" } else { "INACTIVE" };
                write!(f, "Stop button {on_text} - {elevator}")
            }
            OrchestratorEvent::SetAlive { elevator, alive } => {
                let alive_text = if *alive { "RESURRECTED" } else { "KILLED" };
                write!(f, "Elevator {elevator} {alive_text}")
            }
            OrchestratorEvent::Captured { name, elevator } => {
                write!(f, "Elevator {elevator} captured as '{name}'")
            }
            OrchestratorEvent::TearDown(reason) => {
                write!(f, "TEARDOWN - {reason}")
            }
            OrchestratorEvent::OrderUnconfirmed {
                elevator_id,
                order,
                floor,
            } => {
                write!(
                    f,
                    "Order UNCONFIRMED: {elevator_id}  Order: {order:?}  Floor: {floor}"
                )
            }
            OrchestratorEvent::Respawn { attempt, elevator } => {
                write!(f, "Elevator {elevator} respawned - Attempt {attempt}")
            }
        }
    }
}

#[derive(Debug)]
pub struct Tracer {
    trace_tx: mpsc::UnboundedSender<TraceEntry>,
    trace_rx: mpsc::UnboundedReceiver<TraceEntry>,
}

impl Tracer {
    #[must_use]
    pub fn new() -> Self {
        let (trace_tx, trace_rx) = mpsc::unbounded_channel::<TraceEntry>();
        Self { trace_tx, trace_rx }
    }
    pub fn emit(&self, event: OrchestratorEvent) -> Result<()> {
        let entry = event.into();
        println!("{entry}");
        self.trace_tx.send(entry).context("trace channel closed")
    }

    #[must_use]
    pub fn get_sender(&self) -> mpsc::UnboundedSender<TraceEntry> {
        self.trace_tx.clone()
    }

    /// Get the trace from [`OrchestratorEvent::SetupComplete`] to [`OrchestratorEvent::TestComplete`]
    /// or [`OrchestratorEvent::TearDown`] depending on the outcome of the test.
    pub fn get_test_trace(&mut self) -> Result<Vec<TraceEntry>> {
        let mut trace = Vec::new();

        while let Ok(trace_entry) = self.trace_rx.try_recv() {
            trace.push(trace_entry);
        }

        trace.sort_by_key(TraceEntry::timestamp);

        let start_idx = trace
            .iter()
            .position(|t| {
                matches!(
                    t,
                    TraceEntry::Orchestrator {
                        event: OrchestratorEvent::SetupComplete,
                        ..
                    }
                )
            })
            .ok_or_else(|| anyhow!("Could not find SetupComplete in trace"))?;

        let end_idx = trace
            .iter()
            .position(|t| {
                matches!(
                    t,
                    TraceEntry::Orchestrator {
                        event: OrchestratorEvent::TestComplete,
                        ..
                    } | TraceEntry::Orchestrator {
                        // If the test runs into unrecoverable error
                        event: OrchestratorEvent::TearDown(_),
                        ..
                    }
                )
            })
            .ok_or_else(|| anyhow!("Could not find TestComplete or TearDown in trace"))?;

        let trace = trace[start_idx..=end_idx].to_vec();
        anyhow::ensure!(!trace.is_empty(), "Trace is empty");

        Ok(trace)
    }
}

impl Default for Tracer {
    fn default() -> Self {
        Self::new()
    }
}
