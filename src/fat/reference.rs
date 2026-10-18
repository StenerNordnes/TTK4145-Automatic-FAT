use std::fmt::Display;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::protocol::ElevatorId;

///Reference to an elevator
///
/// Either a runtime binding or a specific ID / index
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Eq, Hash)]
#[serde(untagged)]
pub enum ElevatorRef {
    Index(ElevatorId),
    Variable(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ElevatorMatch {
    #[default]
    Any,
    Is(ElevatorRef),
    Not(ElevatorRef),
}

impl<'de> Deserialize<'de> for ElevatorMatch {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Not { not: ElevatorRef },
            Index(usize),
            Name(String),
        }

        match Raw::deserialize(d)? {
            Raw::Not { not } => Ok(ElevatorMatch::Not(not)),
            Raw::Index(i) => Ok(ElevatorMatch::Is(ElevatorRef::Index(ElevatorId(i as u8)))),
            Raw::Name(s) if s == "any" => Ok(ElevatorMatch::Any),
            Raw::Name(s) => match s.as_str() {
                "" => Err(de::Error::custom(format!(
                    "expected `any`, an elevator index, `name`, or `{{not: ...}}`, got `{s}`"
                ))),
                name => Ok(ElevatorMatch::Is(ElevatorRef::Variable(name.to_string()))),
            },
        }
    }
}

impl Serialize for ElevatorMatch {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        match self {
            ElevatorMatch::Any => s.serialize_str("any"),
            ElevatorMatch::Is(r) => r.serialize(s),
            ElevatorMatch::Not(r) => {
                let mut m = s.serialize_map(Some(1))?;
                m.serialize_entry("not", r)?;
                m.end()
            }
        }
    }
}

impl Default for ElevatorRef {
    fn default() -> Self {
        Self::Index(ElevatorId(0))
    }
}

impl Display for ElevatorRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ElevatorRef::Index(elevator_id) => write!(f, "{elevator_id}"),
            ElevatorRef::Variable(var) => write!(f, "{var}"),
        }
    }
}
