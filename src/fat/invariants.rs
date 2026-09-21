use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::{
    config::CONFIG,
    fat::failure::InvariantError,
    protocol::{ElevatorId, Event, Floor, Observation, OrderType},
    trace::{OrchestratorEvent, TraceEntry},
};

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
pub enum Rule {
    /// Ensure the door is open for the minimum amount of time
    DoorTiming {
        open_times: HashMap<ElevatorId, u128>,
    },
    /// Ensure cab orders are not shared between workspaces
    CabOrderIsolation {
        cab_orders: HashMap<Floor, HashSet<ElevatorId>>,
    },
    /// Ensure cab orders, when lit, is eventually serviced
    CabPersistenceRule {
        /// Map of cab orders that have to be serviced
        pending_cab_orders: HashMap<ElevatorId, HashSet<Floor>>,
    },
}

impl Rule {
    #[must_use]
    pub fn all() -> [Rule; 3] {
        [
            Rule::DoorTiming {
                open_times: HashMap::new(),
            },
            Rule::CabOrderIsolation {
                cab_orders: HashMap::new(),
            },
            Rule::CabPersistenceRule {
                pending_cab_orders: HashMap::new(),
            },
        ]
    }

    pub fn verify_rule(&mut self, entry: &TraceEntry) -> Result<(), InvariantError> {
        match self {
            Rule::CabOrderIsolation { cab_orders } => {
                match entry {
                    TraceEntry::Orchestrator {
                        event:
                            OrchestratorEvent::OrderInjected {
                                order: OrderType::Cab,
                                elevator_id,
                                floor,
                            },
                        ..
                    } => {
                        cab_orders.entry(*floor).or_default().insert(*elevator_id);
                    }
                    TraceEntry::Observation(Observation {
                        event:
                            Event::OrderLight {
                                order: OrderType::Cab,
                                floor,
                                on: true,
                            },
                        state,
                        ..
                    }) => {
                        // Have this elevator been injected with cab order?
                        let is_legitimate = cab_orders
                            .get_mut(floor)
                            .is_some_and(|owners| owners.contains(&state.id));

                        if !is_legitimate {
                            return Err(InvariantError::CabOrderIsolationViolation {
                                elevator_id: state.id,
                                floor: *floor,
                            });
                        }
                    }
                    TraceEntry::Observation(Observation {
                        event: Event::DoorLight { on: true },
                        state,
                        ..
                    }) => {
                        if let Some(floor) = state.floor
                            && let Some(owners) = cab_orders.get_mut(&floor)
                        {
                            // The elevator reached the destination and serviced the order.
                            // Revoke its authorization to turn the cab light on for this floor anymore.
                            owners.remove(&state.id);
                            // Ignore if no cab orders exist in the set, could be legitimate hall order clearance
                        }
                    }
                    TraceEntry::Observation(_) | TraceEntry::Orchestrator { .. } => {}
                }
            }
            Rule::DoorTiming { open_times } => {
                if let TraceEntry::Observation(obs) = entry {
                    match obs.event {
                        Event::DoorLight { on: true } => {
                            open_times.insert(obs.elevator_id, obs.unix_us);
                        }
                        Event::DoorLight { on: false } => {
                            if let Some(open_time) = open_times.remove(&obs.elevator_id) {
                                let open_duration_millis = (obs.unix_us - open_time) / 1000;

                                if open_duration_millis < CONFIG.door_open_min_duration_millis {
                                    return Err(InvariantError::DoorTimingViolation {
                                        elevator_id: obs.elevator_id,
                                        duration_ms: open_duration_millis,
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Rule::CabPersistenceRule { pending_cab_orders } => match entry {
                TraceEntry::Observation(Observation {
                    event:
                        Event::OrderLight {
                            order: OrderType::Cab,
                            on: true,
                            floor,
                        },
                    state,
                    ..
                }) => {
                    if state.floor == Some(*floor) && state.door_light {
                        // No new orderlight event will be fired but the cab order should be cleared immediately
                        // Do not add pending cab order
                    } else {
                        // Otherwise add pending order
                        pending_cab_orders
                            .entry(state.id)
                            .or_default()
                            .insert(*floor);
                    }
                }
                TraceEntry::Observation(Observation {
                    event: Event::DoorLight { on: true },
                    state,
                    ..
                }) => {
                    if let Some(floor) = state.floor
                        && let Some(owed_set) = pending_cab_orders.get_mut(&state.id)
                    {
                        owed_set.remove(&floor);
                    }
                }
                TraceEntry::Orchestrator {
                    event: OrchestratorEvent::TestComplete,
                    ..
                } => {
                    let is_all_cleared = pending_cab_orders
                        .values()
                        .into_iter()
                        .all(HashSet::is_empty);

                    if !is_all_cleared {
                        return Err(InvariantError::LostCabOrders(pending_cab_orders.clone()));
                    }
                }
                TraceEntry::Orchestrator { .. } | TraceEntry::Observation(_) => {}
            },
        }
        Ok(())
    }
}
