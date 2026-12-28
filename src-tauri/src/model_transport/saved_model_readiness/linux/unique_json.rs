//! Reject duplicate object members, including in otherwise unused metadata.
use super::{Result, Status};
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Number, Value};
use std::fmt;

struct Unique(Value);

impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        deserializer.deserialize_any(UniqueVisitor)
    }
}

struct UniqueVisitor;

impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = Unique;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JSON without duplicate object members")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut source: A) -> std::result::Result<Unique, A::Error> {
        let mut object = Map::new();
        while let Some((key, Unique(value))) = source.next_entry::<String, Unique>()? {
            if object.insert(key, value).is_some() {
                return Err(de::Error::custom("duplicate object member"));
            }
        }
        Ok(Unique(Value::Object(object)))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut source: A) -> std::result::Result<Unique, A::Error> {
        let mut array = Vec::new();
        while let Some(Unique(value)) = source.next_element::<Unique>()? {
            array.push(value);
        }
        Ok(Unique(Value::Array(array)))
    }

    fn visit_unit<E: de::Error>(self) -> std::result::Result<Unique, E> {
        Ok(Unique(Value::Null))
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> std::result::Result<Unique, E> {
        Ok(Unique(Value::Bool(value)))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> std::result::Result<Unique, E> {
        Ok(Unique(Value::Number(Number::from(value))))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> std::result::Result<Unique, E> {
        Ok(Unique(Value::Number(Number::from(value))))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> std::result::Result<Unique, E> {
        Number::from_f64(value)
            .map(|number| Unique(Value::Number(number)))
            .ok_or_else(|| de::Error::custom("invalid number"))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Unique, E> {
        Ok(Unique(Value::String(value.to_owned())))
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice::<Unique>(bytes)
        .map(|value| value.0)
        .map_err(|_| Status::Unavailable)
}
