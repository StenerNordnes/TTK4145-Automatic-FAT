#[cfg(test)]
mod tests {
    use elevator_orchestrator::{
        fat::{ElevatorMatch, ElevatorRef, FATError, FATStep, FATTest},
        protocol::ElevatorId,
    };
    use serde::Deserialize;

    #[test]
    fn elevator_ref_parses_index_and_variable() {
        let step: FATStep =
            serde_yaml::from_str("action: set_motor\nelevator: 2\nenabled: false").unwrap();
        assert!(matches!(
            step,
            FATStep::SetMotor {
                elevator: ElevatorRef::Index(ElevatorId(2)),
                enabled: false,
                ..
            }
        ));

        let step: FATStep =
            serde_yaml::from_str("action: set_motor\nelevator: mover\nenabled: false").unwrap();
        match step {
            FATStep::SetMotor { elevator, .. } => {
                assert_eq!(elevator, ElevatorRef::Variable("mover".into()));
            }
            _ => panic!("wrong variant"),
        }
    }

    #[test]
    fn elevator_match_forms() {
        #[derive(Deserialize)]
        struct W {
            m: ElevatorMatch,
        }
        assert_eq!(
            serde_yaml::from_str::<W>("m: any").unwrap().m,
            ElevatorMatch::Any
        );
        assert_eq!(
            serde_yaml::from_str::<W>("m: 1").unwrap().m,
            ElevatorMatch::Is(ElevatorRef::Index(ElevatorId(1)))
        );
        assert_eq!(
            serde_yaml::from_str::<W>("m:\n  not: x").unwrap().m,
            ElevatorMatch::Not(ElevatorRef::Variable("x".into()))
        );
    }

    #[test]
    fn unbound_variable_is_rejected() {
        let yaml = r"
name: T
setup: []
steps:
 - action: set_motor
   elevator: never_bound
   enabled: false
verify: []
";
        let test = FATTest::from_string(yaml).unwrap();
        let validate = test.validate();
        assert!(matches!(
            validate,
            Err(FATError::ValidationErrors(ref vec)) if vec.iter().any(|e| matches!(e, FATError::UnboundVariable { name } if name == "never_bound"))
        ));
    }

    #[test]
    fn capture_then_reference_is_accepted() {
        let yaml = r"
name: T
setup: []
steps:
 - action: wait_for
   until:
     condition: any_elevator_moving
   timeout_seconds: 10
   capture_as: mover
   capture_time_as: t0
 - action: set_motor
   elevator: mover
   enabled: false
verify:
 - spec: hall_order_served
   floor: 2
   direction: up
   served_by:
     not: mover
   within_seconds: 30
   clock_starts_at: t0
";
        let test = FATTest::from_string(yaml).unwrap();
        test.validate().unwrap();
    }

    #[test]
    fn wait_for_cannot_exclude_its_own_capture() {
        let yaml = r"
name: T
setup: []
steps:
 - action: wait_for
   until:
     condition: any_elevator_moving
   timeout_seconds: 10
   capture_as: mover
   exclude: mover
verify: []
";
        let test = FATTest::from_string(yaml).unwrap();
        let validate = test.validate();
        println!("{validate:?}");
        assert!(
            matches!(validate,  Err(FATError::ValidationErrors(ref vec)) if vec.iter().any(|e| matches!(e, FATError::DuplicateBinding { name, location } if name == "Variable(\"mover\")" && location == "step 0")))
        );
    }
}
