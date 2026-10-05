use crate::{
    config::CONFIG,
    fat::{
        ElevatorRef, FATError, FATStep, Rule, Verdict, WaitCondition, failure::InvariantError,
        verification::FATVerification,
    },
    harness::Harness,
    protocol::{ElevatorCommand, ElevatorId, Floor, MotorDirection, OrderType},
    trace::{OrchestratorEvent, TraceEntry},
};

use anyhow::{Context, Result};
use itertools::Itertools;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self},
    path::Path,
    time::Duration,
};

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
pub struct FATSetup {
    pub elevator: ElevatorId,
    pub target_floor: Floor,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
pub struct FATTest {
    pub name: String,
    pub setup: Vec<FATSetup>,
    pub steps: Vec<FATStep>,
    pub verify: Vec<FATVerification>,
}

impl FATTest {
    pub fn new(file_name: &str) -> Result<Self, FATError> {
        let file = Path::new(&CONFIG.tests_folder).join(file_name);
        let contents = fs::read_to_string(&file)?;
        let test = Self::from_string(&contents)?;
        test.validate()
    }

    pub fn from_string(contents: &str) -> Result<Self, FATError> {
        serde_yaml::from_str(contents).map_err(FATError::ConfigLoadError)
    }

    pub fn validate(self) -> Result<Self, FATError> {
        let mut errors = Vec::new();

        self.setup
            .iter()
            .duplicates_by(|&e| &e.elevator)
            .for_each(|setup| {
                errors.push(FATError::DuplicateElevatorSetup {
                    elevator: setup.elevator,
                });
            });

        for setup in &self.setup {
            if setup.target_floor.index() >= CONFIG.num_floors {
                errors.push(FATError::InvalidFloor {
                    floor: setup.target_floor.index(),
                    max_floors: CONFIG.num_floors,
                });
            }
        }

        let mut variable_bindings = HashMap::new();

        for (index, step) in self.steps.iter().enumerate() {
            match step {
                FATStep::InjectOrder {
                    order_type,
                    elevator,
                    floor,
                    ..
                } => {
                    if *order_type == OrderType::HallDown && floor.index() == 0
                        || *order_type == OrderType::HallUp
                            && floor.index() == CONFIG.num_floors - 1
                        || floor.index() >= CONFIG.num_floors
                    {
                        errors.push(FATError::InvalidOrder {
                            order_type: *order_type,
                            floor: *floor,
                        });
                    }

                    if let ElevatorRef::Variable(var) = elevator {
                        *variable_bindings.entry(var).or_insert(0) += 1;
                    }
                }
                FATStep::SetObstruction { elevator, .. }
                | FATStep::SetMotor { elevator, .. }
                | FATStep::SetNetwork { elevator, .. }
                | FATStep::SetStopButton { elevator, .. }
                | FATStep::SetAlive { elevator, .. } => {
                    if let ElevatorRef::Variable(var) = elevator {
                        *variable_bindings.entry(var).or_insert(0) += 1;
                    }
                }
                FATStep::SetPacketLoss { percent, .. } => {
                    if *percent > 100 {
                        errors.push(FATError::InvalidPacketLoss { percent: *percent });
                    }
                }
                FATStep::WaitFor {
                    exclude,
                    until,
                    capture_as,
                    ..
                } => {
                    if let Some(ElevatorRef::Variable(var)) = capture_as {
                        *variable_bindings.entry(var).or_insert(0) += 1;
                    }
                    if let Some(ex) = exclude
                        && let Some(capt_as) = capture_as
                        && ex == capt_as
                    {
                        errors.push(FATError::DuplicateBinding {
                            name: format!("{capt_as:?}"),
                            location: format!("step {index}"),
                        });
                    }

                    match until {
                        WaitCondition::AnyElevatorMoving | WaitCondition::AllIdle => {}
                        WaitCondition::ElevatorAtFloor { elevator, floor }
                        | WaitCondition::DoorOpen { elevator, floor } => {
                            if floor.index() >= CONFIG.num_floors {
                                errors.push(FATError::InvalidFloor {
                                    floor: floor.index(),
                                    max_floors: CONFIG.num_floors,
                                });
                            }

                            if let ElevatorRef::Variable(var) = elevator {
                                *variable_bindings.entry(var).or_insert(0) += 1;
                            }
                        }
                        WaitCondition::ElevatorMoving { elevator } => {
                            if let ElevatorRef::Variable(var) = elevator {
                                *variable_bindings.entry(var).or_insert(0) += 1;
                            }
                        }
                        WaitCondition::OrderLight {
                            elevator,
                            order_type,
                            floor,
                            ..
                        } => {
                            if *order_type == OrderType::HallDown && floor.index() == 0
                                || *order_type == OrderType::HallUp
                                    && floor.index() == CONFIG.num_floors - 1
                                || floor.index() >= CONFIG.num_floors
                            {
                                errors.push(FATError::InvalidOrder {
                                    order_type: *order_type,
                                    floor: *floor,
                                });
                            }
                            if let Some(ElevatorRef::Variable(var)) = elevator {
                                *variable_bindings.entry(var).or_insert(0) += 1;
                            }
                        }
                    }
                }
                FATStep::Wait { .. } => {}
            }
        }

        let binding_errors = variable_bindings.iter().filter_map(|(&binding, count)| {
            if *count == 1 {
                Some(FATError::UnboundVariable {
                    name: binding.clone(),
                })
            } else {
                None
            }
        });

        errors.extend(binding_errors);

        if !errors.is_empty() {
            return Err(FATError::ValidationErrors(errors));
        }

        Ok(self)
    }

    pub async fn run_setup(&self, harness: &mut Harness) -> Result<()> {
        harness
            .fleet
            .join_all(Duration::from_secs(30), |state| {
                state.direction == MotorDirection::Stop
                    && state.client_connected
                    && !state.door_light
            })
            .await
            .context("Timed out waiting for elevators to start up")?;

        for setup_step in &self.setup {
            harness
                .fleet
                .send_command(
                    &setup_step.elevator,
                    ElevatorCommand::PressButton {
                        order: OrderType::Cab,
                        floor: setup_step.target_floor,
                        hold: false,
                    },
                )
                .await
                .with_context(|| {
                    format!(
                        "Failed to send Cab order to elevator {:?} at floor {:?}",
                        setup_step.elevator, setup_step.target_floor
                    )
                })?;
        }

        // Wait for steady state
        harness
            .fleet
            .join_all(Duration::from_secs(30), |state| {
                let target_floor = self
                    .setup
                    .iter()
                    .find(|&setup| setup.elevator == state.id)
                    .map(|target_setup| target_setup.target_floor);

                state.direction == MotorDirection::Stop
                    && (target_floor.is_none() || Some(state.floor) == Some(target_floor))
                    && !state.door_light
                    && state.lights.iter().flatten().all(|on| !on)
            })
            .await
            .context("Timed out waiting for elevators to settle after setup")
    }

    pub async fn run_steps(&self, harness: &mut Harness) -> Result<()> {
        for test_step in &self.steps {
            match test_step {
                FATStep::InjectOrder {
                    order_type,
                    elevator,
                    floor,
                    capture_time_as,
                } => {
                    let id = harness.resolve_variable(elevator)?;
                    harness.bind_time(capture_time_as);

                    let mut confirmed = false;
                    for attempt in 1..=CONFIG.max_order_retries {
                        harness
                        .fleet
                        .send_command(
                            &id,
                            ElevatorCommand::PressButton {
                                floor: *floor,
                                order: *order_type,
                                hold: false,
                            },
                        )
                        .await
                        .with_context(|| format!("Failed to send PressButton command with {order_type:?} to elevator {elevator:?} at floor {floor:?}"))?;

                        harness.tracer.emit(OrchestratorEvent::OrderInjected {
                            elevator_id: id,
                            order: *order_type,
                            floor: *floor,
                            attempt,
                        })?;

                        confirmed = harness
                            .fleet
                            .wait_for_elevator(
                                CONFIG.order_confirmation_timeout_millis,
                                &id,
                                |state| {
                                    state.lights[floor.index()][order_type.index()]
                                        || (state.door_light && state.floor == Some(*floor))
                                },
                            )
                            .await
                            .is_ok();

                        if confirmed {
                            break;
                        }
                    }

                    if !confirmed {
                        harness.tracer.emit(OrchestratorEvent::OrderUnconfirmed {
                            elevator_id: id,
                            order: *order_type,
                            floor: *floor,
                        })?;
                    }
                }
                FATStep::Wait { seconds } => {
                    harness.tracer.emit(OrchestratorEvent::Wait)?;
                    tokio::time::sleep(Duration::from_secs(*seconds)).await;
                }
                FATStep::WaitFor {
                    timeout,
                    until,
                    capture_as,
                    capture_time_as,
                    ..
                } => {
                    harness
                        .tracer
                        .emit(OrchestratorEvent::WaitFor(until.clone()))?;

                    if let Some(id) = until.wait(harness, *timeout).await?
                        && let Some(name) = capture_as
                    {
                        harness.bind_variable(name, id);
                        harness.tracer.emit(OrchestratorEvent::Captured {
                            name: name.clone(),
                            elevator: id,
                        })?;
                    }

                    // Bind time to when the condition is met
                    harness.bind_time(capture_time_as);
                }
                FATStep::SetObstruction {
                    elevator,
                    active,
                    capture_time_as,
                } => {
                    let id = harness.resolve_variable(elevator)?;

                    harness
                        .fleet
                        .send_command(&id, ElevatorCommand::SetObstruction { active: *active })
                        .await
                        .with_context(|| {
                            format!("Failed to send SetObstruction command active: {active}")
                        })?;

                    harness.bind_time(capture_time_as);

                    harness.tracer.emit(OrchestratorEvent::ObstructionSet {
                        elevator: id,
                        active: *active,
                    })?;
                }
                FATStep::SetMotor {
                    elevator,
                    enabled,
                    capture_time_as,
                } => {
                    let id = harness.resolve_variable(elevator)?;

                    harness
                        .fleet
                        .send_command(&id, ElevatorCommand::SetMotor { enabled: *enabled })
                        .await
                        .with_context(|| {
                            format!("Failed to send SetMotor command enabled: {enabled}")
                        })?;

                    harness.bind_time(capture_time_as);

                    harness.tracer.emit(OrchestratorEvent::MotorSet {
                        elevator: id,
                        enabled: *enabled,
                    })?;
                }
                FATStep::SetNetwork {
                    connected,
                    elevator,
                    capture_time_as,
                } => {
                    let id = harness.resolve_variable(elevator)?;

                    harness
                        .network
                        .set_connected(&id, *connected)
                        .await
                        .with_context(|| {
                            format!("Failed to set network connected: {connected} to elevator {elevator:?}")
                        })?;

                    harness.bind_time(capture_time_as);

                    harness
                        .tracer
                        .emit(OrchestratorEvent::NetworkConnectionSet {
                            elevator: id,
                            connected: *connected,
                        })?;
                }
                FATStep::SetPacketLoss {
                    percent,
                    capture_time_as,
                } => {
                    harness
                        .network
                        .set_packet_loss(*percent)
                        .await
                        .with_context(|| format!("Failed to set packet loss to {percent}%"))?;

                    harness.bind_time(capture_time_as);

                    harness
                        .tracer
                        .emit(OrchestratorEvent::PacketLossSet { percent: *percent })?;
                }
                FATStep::SetStopButton {
                    elevator,
                    pressed,
                    capture_time_as,
                } => {
                    let id = harness.resolve_variable(elevator)?;

                    harness
                        .fleet
                        .send_command(
                            &id,
                            ElevatorCommand::SetStopButton { pressed: *pressed },
                        )
                        .await
                        .with_context(|| format!("Failed to send SetStopButton command to pressed: {pressed} for elevator {elevator:?}"))?;

                    harness.bind_time(capture_time_as);

                    harness.tracer.emit(OrchestratorEvent::StopButtonSet {
                        elevator: id,
                        pressed: *pressed,
                    })?;
                }
                FATStep::SetAlive {
                    elevator,
                    alive,
                    capture_time_as,
                } => {
                    let id = harness.resolve_variable(elevator)?;

                    harness
                        .network
                        .set_elevator_alive(&id, *alive)
                        .await
                        .with_context(|| {
                            format!(
                                "Failed to {} elevator {elevator:?} container",
                                if *alive { "ressurect" } else { "kill" }
                            )
                        })?;

                    harness.bind_time(capture_time_as);

                    harness.tracer.emit(OrchestratorEvent::SetAlive {
                        elevator: id,
                        alive: *alive,
                    })?;
                }
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn verify_invariants(&self, trace: &[TraceEntry]) -> Vec<InvariantError> {
        let mut rules = Rule::all();
        let mut failures = Vec::new();

        for entry in trace {
            for rule in &mut rules {
                if let Err(err) = rule.verify_rule(entry) {
                    failures.push(err);
                }
            }
        }
        failures
    }

    #[must_use]
    pub fn verify(&self, _trace: &[TraceEntry]) -> Vec<Verdict> {
        Vec::new()
    }

    pub async fn run(&self, harness: &mut Harness) -> Result<()> {
        harness
            .tracer
            .emit(OrchestratorEvent::Start(self.name.clone()))?;
        self.run_setup(harness).await?;
        harness.tracer.emit(OrchestratorEvent::SetupComplete)?;

        let monitor = harness.monitor_faults();

        tokio::select! {
            result = self.run_steps(harness) => {
                result?;
            }
            fatal_err = monitor => {
                return Err(fatal_err);
            }
        }

        harness.tracer.emit(OrchestratorEvent::TestComplete)
    }
}
