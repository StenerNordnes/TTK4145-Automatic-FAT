use crate::{
    fat::{ElevatorRef, WaitCondition},
    protocol::{ElevatorId, Floor, Observation, OrderType},
};
use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TraceEntry {
    Observation(Observation),
    Orchestrator {
        unix_us: u128,
        event: OrchestratorEvent,
    },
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
        println!("{event:?}");
        self.trace_tx
            .send(event.into())
            .context("trace channel closed")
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
