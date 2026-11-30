//! JSON parsing that gives the same answer whatever `serde_json` features a build enables.
//!
//! `serde_json` parses into its own `Value` through keys it reserves for raw values and for
//! arbitrary precision numbers. Which of them exist depends on the features other crates enable,
//! and a raw value parses its content again with a new depth limit.

use std::fmt;

use serde::Deserializer;
use serde::de::{DeserializeSeed, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use super::AbstainReason;

/// Deepest nesting of arrays and objects. It is below the limit of `serde_json`, and far above what
/// a text object uses.
const MAX_DEPTH: usize = 64;
/// Start of every key `serde_json` reserves.
const PRIVATE_KEYS: &str = "$serde_json::private::";

/// Parses one JSON document with nothing after it.
///
/// Refuses reserved keys, fractional numbers, and nesting above [`MAX_DEPTH`]. Integers would be
/// refused as well in a build with the `arbitrary_precision` feature, which reports every number as
/// a reserved key.
pub(super) fn parse_json(encoded: &str) -> Result<Value, AbstainReason> {
    let mut deserializer = serde_json::Deserializer::from_str(encoded);
    let value = ValueSeed { depth: MAX_DEPTH }
        .deserialize(&mut deserializer)
        .map_err(|_| AbstainReason::Malformed)?;
    deserializer.end().map_err(|_| AbstainReason::Malformed)?;
    Ok(value)
}

/// Builds one value that may hold `depth` more levels of arrays and objects.
#[derive(Clone, Copy)]
struct ValueSeed {
    depth: usize,
}

impl ValueSeed {
    fn nested<E: Error>(self) -> Result<Self, E> {
        self.depth
            .checked_sub(1)
            .map(|depth| Self { depth })
            .ok_or_else(|| E::custom("nested too deeply"))
    }
}

impl<'de> DeserializeSeed<'de> for ValueSeed {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for ValueSeed {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value without fractional numbers or reserved keys")
    }

    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E: Error>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E: Error>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_str<E: Error>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut access: A) -> Result<Value, A::Error> {
        let seed = self.nested()?;
        let mut items = Vec::new();
        while let Some(item) = access.next_element_seed(seed)? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Value, A::Error> {
        let seed = self.nested()?;
        let mut object = Map::new();
        // The key is checked after its escapes are resolved and before its value is read.
        while let Some(key) = access.next_key::<String>()? {
            if key.starts_with(PRIVATE_KEYS) {
                return Err(A::Error::custom("reserved key"));
            }
            object.insert(key, access.next_value_seed(seed)?);
        }
        Ok(Value::Object(object))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_values_parse_as_they_are() {
        let encoded = r#"{"a":[null,true,-3,18446744073709551615,"qé\n"],"b":{"":{}},"a2":1}"#;
        let expected: Value = serde_json::from_str(encoded).unwrap();
        assert_eq!(parse_json(encoded), Ok(expected));
    }

    #[test]
    fn fractions_and_trailing_content_are_refused() {
        for encoded in ["1.5", "[1e2]", "18446744073709551616", "{} {}", "", "{"] {
            assert_eq!(parse_json(encoded), Err(AbstainReason::Malformed));
        }
    }

    #[test]
    fn reserved_keys_are_refused_with_and_without_escapes() {
        for key in [
            "$serde_json::private::RawValue",
            "\x5cu0024serde_json::private::RawValue",
            "$serde_json::private::Number",
            "$serde_json::\x5cu0070rivate::Number",
            "$serde_json::private::anything",
        ] {
            for encoded in [
                format!(r#"{{"{key}":"1"}}"#),
                format!(r#"[{{"a":1,"{key}":"1"}}]"#),
            ] {
                assert_eq!(
                    parse_json(&encoded),
                    Err(AbstainReason::Malformed),
                    "{encoded}"
                );
            }
        }
        // The same text as a value, or a key that only contains it, is content.
        assert!(parse_json(r#"["$serde_json::private::RawValue"]"#).is_ok());
        assert!(parse_json(r#"{"x$serde_json::private::RawValue":1}"#).is_ok());
    }

    #[test]
    fn depth_is_bounded_for_arrays_and_objects() {
        for (open, inner, close) in [("[", "1", "]"), (r#"{"a":"#, "1", "}")] {
            let nested =
                |depth: usize| format!("{}{inner}{}", open.repeat(depth), close.repeat(depth));
            assert!(parse_json(&nested(MAX_DEPTH)).is_ok());
            assert_eq!(
                parse_json(&nested(MAX_DEPTH + 1)),
                Err(AbstainReason::Malformed)
            );
            assert_eq!(parse_json(&nested(100_000)), Err(AbstainReason::Malformed));
        }
    }
}
