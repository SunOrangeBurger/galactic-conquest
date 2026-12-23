use serde::{Serialize, Serializer};

/// A fixed-point number with 3 decimals. Sent as a plain JSON number, with
/// no decimals when it is whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Milli(pub i64);

impl Serialize for Milli {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 % 1000 {
            0 => s.serialize_i64(self.0 / 1000),
            _ => s.serialize_f64(self.0 as f64 / 1000.0),
        }
    }
}
