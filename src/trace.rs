use crate::{
    fat::{ElevatorRef, WaitCondition},
    protocol::{ElevatorId, Floor, Observation, OrderType},
};
use anyhow::{Context, Result};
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
    SetAlive(bool),
    Captured {
        name: ElevatorRef,
        elevator: ElevatorId,
    },
    TearDown(String),
}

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

    pub fn get_trace(&mut self) -> Vec<TraceEntry> {
        let mut trace = Vec::new();

        while let Ok(trace_entry) = self.trace_rx.try_recv() {
            trace.push(trace_entry);
        }

        trace
    }
}

impl Default for Tracer {
    fn default() -> Self {
        Self::new()
    }
}
