use crate::{
    config::CONFIG,
    fat::failure::InvariantError,
    protocol::{ElevatorId, Event, Floor, MotorDirection, Observation, OrderType},
    trace::{OrchestratorEvent, TraceEntry},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use strum::EnumIter;
use strum::IntoEnumIterator;

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq, EnumIter)]
pub enum Rule {
    // ------- SAFETY ---------
    /// Ensure the elevator does not move with door open
    MovementWithOpenDoor,
    /// Ensure the door is not open between floors
    DoorOpenBetweenFloors,
    /// Ensure an elevator never stops between floors
    StoppedBetweenFloors,
    /// Ensure a door is never closed with the obstruction activated
    ObstructedDoorClose {
        /// Current active obstructions per elevator mapped to the latest obstruction command injection
        current_obstructions: HashSet<ElevatorId>,
    },

    // ------- ORDERS ---------
    /// Ensure cab orders are not shared between workspaces
    CabOrderIsolation {
        cab_orders: HashMap<Floor, HashSet<ElevatorId>>,
    },
    /// Ensure cab orders, when lit, is eventually serviced
    CabPersistence {
        /// Map of cab orders that have to be serviced
        pending_cab_orders: HashMap<ElevatorId, HashSet<Floor>>,
    },
    /// Ensures every hall order is eventually serviced
    HallPersistence {
        pending_hall_orders: HashSet<(OrderType, Floor)>,
    },
    /// Ensure an elevator arriving at a floor should not clear both up and down calls simultaneously.
    DirectionalClearanceRule {
        cleared_lights: HashMap<ElevatorId, HashSet<(Floor, OrderType)>>,
    },
    /// Ensure the cab lights are turned off when the call is serviced
    LightSyncRule,

    // ------ TIMING ---------
    /// Ensure the door is open for the minimum amount of time
    DoorTiming {
        open_times: HashMap<ElevatorId, u128>,
    },
    /// Ensure the door stays open for [`Config::door_open_min_duration_millis`] after obstruction ends
    ObstructionDoorTiming {
        obstruction_end_times: HashMap<ElevatorId, u128>,
    },
    /// Ensure a pressed button lights up within the max retry attempts
    LightResponse {
        disconnected: HashSet<ElevatorId>,
        dead: HashSet<ElevatorId>,
    },

    // ------- MISC -----------
    /// Ensure the elevator does not stop on floors with no orders unecessarily
    NoUnecessaryStops,
}

impl Rule {
    #[must_use]
    pub fn all() -> Vec<Self> {
        Rule::iter().collect()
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
                                ..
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
                        unix_us,
                        ..
                    }) => {
                        // Have this elevator been injected with cab order?
                        let is_legitimate = cab_orders
                            .get_mut(floor)
                            .is_some_and(|owners| owners.contains(&state.id));

                        if !is_legitimate {
                            return Err(InvariantError::CabOrderIsolation {
                                elevator_id: state.id,
                                floor: *floor,
                                unix_us: *unix_us,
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
                                    return Err(InvariantError::DoorTiming {
                                        elevator_id: obs.elevator_id,
                                        duration_ms: open_duration_millis,
                                        unix_us: obs.unix_us,
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Rule::CabPersistence { pending_cab_orders } => match entry {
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
                    event: OrchestratorEvent::TestComplete | OrchestratorEvent::TearDown(_),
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
            Rule::MovementWithOpenDoor => match entry {
                TraceEntry::Observation(obs) => {
                    if obs.state.direction != MotorDirection::Stop && obs.state.door_light {
                        return Err(InvariantError::MovementWithDoorOpen {
                            elevator_id: obs.state.id,
                            unix_us: obs.unix_us,
                        });
                    }
                }
                TraceEntry::Orchestrator { .. } => {}
            },
            Rule::DoorOpenBetweenFloors => match entry {
                TraceEntry::Observation(obs) => {
                    if obs.state.door_light && obs.state.floor.is_none() {
                        return Err(InvariantError::DoorOpenBetweenFloors {
                            elevator_id: obs.state.id,
                            unix_us: obs.unix_us,
                        });
                    }
                }
                TraceEntry::Orchestrator { .. } => {}
            },
            Rule::ObstructedDoorClose {
                current_obstructions,
            } => match entry {
                TraceEntry::Observation(obs) => {
                    if current_obstructions.contains(&obs.elevator_id) {
                        if obs.state.direction != MotorDirection::Stop {
                            return Err(InvariantError::MovementWhileObstructed {
                                elevator_id: obs.elevator_id,
                                unix_us: obs.unix_us,
                            });
                        }

                        if !obs.state.door_light {
                            return Err(InvariantError::DoorClosedWhileObstructed {
                                elevator_id: obs.elevator_id,
                                unix_us: obs.unix_us,
                            });
                        }
                    }
                }
                TraceEntry::Orchestrator {
                    event: OrchestratorEvent::ObstructionSet { elevator, active },
                    ..
                } => {
                    if *active {
                        current_obstructions.insert(*elevator);
                    } else {
                        current_obstructions.remove(elevator);
                    }
                }
                TraceEntry::Orchestrator { .. } => {}
            },
            Rule::LightSyncRule => {
                if let TraceEntry::Observation(Observation {
                    state,
                    event: Event::FloorDeparture { floor, direction },
                    elevator_id,
                    unix_us,
                    ..
                }) = entry
                {
                    let lit = state.lights[floor.index()];
                    let unserviced = if lit[OrderType::Cab.index()] {
                        Some(OrderType::Cab)
                    } else if *direction == MotorDirection::Up && lit[OrderType::HallUp.index()] {
                        Some(OrderType::HallUp)
                    } else if *direction == MotorDirection::Down && lit[OrderType::HallDown.index()]
                    {
                        Some(OrderType::HallDown)
                    } else {
                        None
                    };

                    if let Some(order) = unserviced {
                        return Err(InvariantError::LeaveUnservicedOrder {
                            elevator_id: *elevator_id,
                            floor: *floor,
                            order,
                            unix_us: *unix_us,
                        });
                    }
                }
            }
            Rule::HallPersistence {
                pending_hall_orders,
            } => match entry {
                TraceEntry::Observation(Observation {
                    event:
                        Event::OrderLight {
                            order,
                            floor,
                            on: true,
                        },
                    state,
                    ..
                }) if *order == OrderType::HallUp || *order == OrderType::HallDown => {
                    // If someone presses the button immediately while door is open, ignore request
                    let fulfills_immediately = state.floor == Some(*floor)
                        && state.door_light
                        && (*order == OrderType::HallUp && state.direction != MotorDirection::Down
                            || *order == OrderType::HallDown
                                && state.direction != MotorDirection::Up);

                    if !fulfills_immediately {
                        pending_hall_orders.insert((*order, *floor));
                    }
                }
                TraceEntry::Observation(Observation {
                    event: Event::DoorLight { on: true },
                    state,
                    ..
                }) => {
                    if let Some(floor) = state.floor {
                        if state.direction != MotorDirection::Down {
                            pending_hall_orders.remove(&(OrderType::HallUp, floor));
                        }

                        if state.direction != MotorDirection::Up {
                            pending_hall_orders.remove(&(OrderType::HallDown, floor));
                        }
                    }
                }
                TraceEntry::Orchestrator {
                    event: OrchestratorEvent::TestComplete | OrchestratorEvent::TearDown(_),
                    ..
                } => {
                    if !pending_hall_orders.is_empty() {
                        return Err(InvariantError::LostHallOrders(pending_hall_orders.clone()));
                    }
                }
                TraceEntry::Observation(_) | TraceEntry::Orchestrator { .. } => {}
            },
            Rule::DirectionalClearanceRule { cleared_lights } => match entry {
                TraceEntry::Observation(Observation {
                    event:
                        Event::OrderLight {
                            order,
                            on: false,
                            floor,
                        },
                    state,
                    elevator_id,
                    ..
                }) if *order == OrderType::HallUp || *order == OrderType::HallDown => {
                    // If the door is open, it implies the elevator claims it is serving this order
                    if state.door_light && state.floor == Some(*floor) {
                        cleared_lights
                            .entry(*elevator_id)
                            .or_default()
                            .insert((*floor, *order));
                    }
                }

                TraceEntry::Observation(Observation {
                    event: Event::FloorDeparture { floor, direction },
                    elevator_id,
                    unix_us,
                    ..
                }) => {
                    if let Some(cleared) = cleared_lights.get_mut(elevator_id) {
                        if *direction == MotorDirection::Up
                            && cleared.contains(&(*floor, OrderType::HallDown))
                        {
                            return Err(InvariantError::IllegalDirectionalClearance {
                                elevator_id: *elevator_id,
                                floor: *floor,
                                unix_us: *unix_us,
                                direction: *direction,
                                order_type: OrderType::HallDown,
                            });
                        }

                        if *direction == MotorDirection::Down
                            && cleared.contains(&(*floor, OrderType::HallUp))
                        {
                            return Err(InvariantError::IllegalDirectionalClearance {
                                elevator_id: *elevator_id,
                                floor: *floor,
                                unix_us: *unix_us,
                                direction: *direction,
                                order_type: OrderType::HallUp,
                            });
                        }

                        // Clear the tracking set for the next floor
                        cleared.clear();
                    }
                }
                _ => {}
            },
            Rule::StoppedBetweenFloors => match entry {
                TraceEntry::Observation(obs) => {
                    if obs.state.direction == MotorDirection::Stop && obs.state.floor.is_none() {
                        return Err(InvariantError::StoppedBetweenFloors {
                            elevator_id: obs.elevator_id,
                            unix_us: obs.unix_us,
                        });
                    }
                }
                TraceEntry::Orchestrator { .. } => {}
            },
            Rule::LightResponse { disconnected, dead } => match entry {
                TraceEntry::Orchestrator {
                    event: OrchestratorEvent::SetAlive { elevator, alive },
                    ..
                } => {
                    if *alive {
                        dead.remove(elevator);
                    } else {
                        dead.insert(*elevator);
                    }
                }
                TraceEntry::Orchestrator {
                    event:
                        OrchestratorEvent::NetworkConnectionSet {
                            elevator,
                            connected,
                        },
                    ..
                } => {
                    if *connected {
                        disconnected.remove(elevator);
                    } else {
                        disconnected.insert(*elevator);
                    }
                }
                TraceEntry::Orchestrator {
                    unix_us,
                    event:
                        OrchestratorEvent::OrderUnconfirmed {
                            elevator_id,
                            order,
                            floor,
                        },
                } => {
                    // Return error unless elevator is dead or it is an hall order on a disconnected elevator
                    if !dead.contains(elevator_id)
                        && (!order.is_hall_order() || !disconnected.contains(elevator_id))
                    {
                        return Err(InvariantError::OrderConfirmationTimeout {
                            order: *order,
                            floor: *floor,
                            unix_us: *unix_us,
                        });
                    }
                }
                TraceEntry::Observation(_) | TraceEntry::Orchestrator { .. } => {}
            },
            Rule::ObstructionDoorTiming {
                obstruction_end_times,
            } => match entry {
                TraceEntry::Orchestrator {
                    unix_us,
                    event:
                        OrchestratorEvent::ObstructionSet {
                            elevator,
                            active: false,
                        },
                } => {
                    obstruction_end_times.insert(*elevator, *unix_us);
                }
                TraceEntry::Observation(Observation {
                    event: Event::DoorLight { on: false },
                    elevator_id,
                    unix_us,
                    ..
                }) => {
                    if let Some(end_time) = obstruction_end_times.remove(elevator_id) {
                        let open_after_release_millis = (unix_us - end_time) / 1000;

                        if open_after_release_millis < CONFIG.door_open_min_duration_millis {
                            return Err(InvariantError::ObstructionDoorTiming {
                                elevator_id: *elevator_id,
                                duration_ms: open_after_release_millis,
                                unix_us: *unix_us,
                            });
                        }
                    }
                }
                TraceEntry::Orchestrator { .. } | TraceEntry::Observation(_) => {}
            },
            Rule::NoUnecessaryStops => {}
        }
        Ok(())
    }
}
