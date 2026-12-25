//! Parsing what agents send. One bad order never spoils the others.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Track {
    Military,
    Economy,
    Population,
    Tech,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Warship,
    Scout,
}

/// Ids are indexes: planet 3 is "P4" on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Invest { track: Track, amount: i64 },
    Build { planet: usize, unit: Unit, quantity: i64 },
    Move { fleet: u32, system: usize },
    LaunchMission { fleet: u32, system: usize },
    Survey { fleet: u32, planet: usize },
    Colonize { fleet: u32, planet: usize },
    Attack { fleet: u32, planet: usize },
    Broadcast,
}

/// Why a whole message was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageError {
    MalformedJson,
    SchemaViolation,
    WrongTick,
    LateSubmission,
    CivFallen,
    UnknownType,
    MatchStarted,
}

/// Why one order was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderError {
    UnknownAction,
    InvalidField,
    TooManyActions,
    ConflictingOrders,
    InsufficientCredits,
    NotVisible,
    NotOwner,
    InvalidTarget,
    FleetUnavailable,
    NotCharted,
    AlreadyCharted,
    NotSurveyed,
    HomeNotSurveyed,
    NoRoute,
    BroadcastLocked,
    NotInStrikeback,
    AlreadyUsed,
}

pub type ParsedOrder = Result<Order, OrderError>;

/// Reads a whole message: the tick it is for, and its orders.
pub fn parse_message(body: &[u8]) -> Result<(u32, Vec<Value>), MessageError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| MessageError::MalformedJson)?;
    let tick = value.get("tick").and_then(Value::as_u64);
    let actions = value.get("actions").and_then(Value::as_array);
    match (tick.and_then(|t| u32::try_from(t).ok()), actions) {
        (Some(tick), Some(actions)) => Ok((tick, actions.clone())),
        _ => Err(MessageError::SchemaViolation),
    }
}

/// Reads a team's choice of starting type.
pub fn parse_choice(body: &[u8]) -> Result<String, MessageError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| MessageError::MalformedJson)?;
    let name = value.get("type").and_then(Value::as_str);
    name.map(String::from).ok_or(MessageError::SchemaViolation)
}

pub fn parse_order(value: &Value) -> ParsedOrder {
    use OrderError::InvalidField;
    let id = |field: &str, prefix: char| -> Result<usize, OrderError> {
        let digits = value.get(field).and_then(Value::as_str);
        let digits = digits.and_then(|s| s.strip_prefix(prefix)).ok_or(InvalidField)?;
        match digits.bytes().all(|b| b.is_ascii_digit()) {
            true => digits.parse::<u32>().ok().and_then(|n| n.checked_sub(1)),
            false => None,
        }
        .map(|n| n as usize)
        .ok_or(InvalidField)
    };
    let whole = |field: &str| -> Result<i64, OrderError> {
        let n = value.get(field).and_then(Value::as_i64).ok_or(InvalidField)?;
        // The upper limit keeps later sums far away from overflow.
        if (1..=1_000_000_000).contains(&n) {
            Ok(n)
        } else {
            Err(InvalidField)
        }
    };
    let fleet = || id("fleet", 'F').map(|n| n as u32);
    fn named<T: serde::de::DeserializeOwned>(v: &Value, field: &str) -> Result<T, OrderError> {
        let name = v.get(field).cloned().ok_or(InvalidField)?;
        serde_json::from_value(name).map_err(|_| InvalidField)
    }
    Ok(match value.get("type").and_then(Value::as_str) {
        Some("invest") => Order::Invest { track: named(value, "track")?, amount: whole("amount")? },
        Some("build") => Order::Build {
            planet: id("planet", 'P')?,
            unit: named(value, "unit")?,
            quantity: whole("quantity")?,
        },
        Some("move") => Order::Move { fleet: fleet()?, system: id("system", 'S')? },
        Some("launch_mission") => {
            Order::LaunchMission { fleet: fleet()?, system: id("system", 'S')? }
        }
        Some("survey") => Order::Survey { fleet: fleet()?, planet: id("planet", 'P')? },
        Some("colonize") => Order::Colonize { fleet: fleet()?, planet: id("planet", 'P')? },
        Some("attack") => Order::Attack { fleet: fleet()?, planet: id("planet", 'P')? },
        Some("broadcast") => Order::Broadcast,
        _ => return Err(OrderError::UnknownAction),
    })
}

pub fn planet_id(index: usize) -> String {
    format!("P{}", index + 1)
}

pub fn system_id(index: usize) -> String {
    format!("S{}", index + 1)
}

pub fn fleet_id(index: u32) -> String {
    format!("F{}", index + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_example_message_from_the_spec_is_understood() {
        let body = br#"{"tick": 14, "actions": [
            {"type": "survey", "fleet": "F5", "planet": "P6"},
            {"type": "invest", "track": "tech", "amount": 100},
            {"type": "build", "planet": "P4", "unit": "warship", "quantity": 20}]}"#;
        let (tick, actions) = parse_message(body).unwrap();
        let orders: Vec<_> = actions.iter().map(|a| parse_order(a).unwrap()).collect();
        assert_eq!(tick, 14);
        assert_eq!(
            orders,
            [
                Order::Survey { fleet: 4, planet: 5 },
                Order::Invest { track: Track::Tech, amount: 100 },
                Order::Build { planet: 3, unit: Unit::Warship, quantity: 20 },
            ]
        );
    }

    #[test]
    fn broken_messages_are_told_apart() {
        assert_eq!(parse_message(b"{oops"), Err(MessageError::MalformedJson));
        for body in ["[]", r#"{"tick": 1}"#, r#"{"tick": -1, "actions": []}"#] {
            assert_eq!(parse_message(body.as_bytes()), Err(MessageError::SchemaViolation));
        }
    }

    #[test]
    fn bad_orders_get_a_code() {
        assert_eq!(parse_order(&json!({"type": "dance"})), Err(OrderError::UnknownAction));
        assert_eq!(parse_order(&json!(7)), Err(OrderError::UnknownAction));
        for bad in [
            json!({"type": "invest", "track": "luck", "amount": 1}),
            json!({"type": "invest", "track": "tech", "amount": 0}),
            json!({"type": "invest", "track": "tech", "amount": 1.5}),
            json!({"type": "invest", "track": "tech", "amount": i64::MAX}),
            json!({"type": "move", "fleet": "F1"}),
            json!({"type": "move", "fleet": "F0", "system": "S1"}),
            json!({"type": "move", "fleet": "F+1", "system": "S1"}),
            json!({"type": "attack", "fleet": "F1", "planet": "S1"}),
        ] {
            assert_eq!(parse_order(&bad), Err(OrderError::InvalidField), "{bad}");
        }
    }
}
