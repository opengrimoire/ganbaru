//! Parsing of JSON text that came from another device.

use std::fmt;

use serde::Deserializer;
use serde::de::{DeserializeOwned, DeserializeSeed, Error, MapAccess, SeqAccess, Visitor};

/// Start of every key `serde_json` reserves.
const PRIVATE_KEYS: &str = "$serde_json::private::";

/// Parses JSON from another device.
///
/// `serde_json` reads the string under a reserved raw value key as a new document with a new depth
/// limit, so a small text can nest deep enough to overflow the stack of whoever parses it. Reserved
/// keys are therefore refused at every depth before the text is parsed.
///
/// # Errors
/// Malformed JSON, JSON of another shape, and JSON with a reserved key.
pub fn parse<T: DeserializeOwned>(text: &str) -> Result<T, serde_json::Error> {
    let mut deserializer = serde_json::Deserializer::from_str(text);
    NoReservedKeys.deserialize(&mut deserializer)?;
    deserializer.end()?;
    serde_json::from_str(text)
}

/// Reads one value and keeps nothing.
#[derive(Clone, Copy)]
struct NoReservedKeys;

impl<'de> DeserializeSeed<'de> for NoReservedKeys {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for NoReservedKeys {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value without reserved keys")
    }

    fn visit_unit<E: Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_bool<E: Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }

    fn visit_i64<E: Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }

    fn visit_u64<E: Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }

    fn visit_f64<E: Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E: Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut access: A) -> Result<(), A::Error> {
        while access.next_element_seed(self)?.is_some() {}
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<(), A::Error> {
        // The key is checked after its escapes are resolved and before its value is read.
        while let Some(key) = access.next_key::<String>()? {
            if key.starts_with(PRIVATE_KEYS) {
                return Err(A::Error::custom("reserved key"));
            }
            access.next_value_seed(self)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn plain_values_parse_as_they_are() {
        for text in [
            r#"{"a":[null,true,-3,18446744073709551615,1.5,1e300,"qé\n"],"b":{"":{}}}"#,
            r#"{"text":"$serde_json::private::RawValue"}"#,
            r#"{"a":1,"a":2}"#,
            "18446744073709551616",
            "\"x\"",
        ] {
            let expected: Value = serde_json::from_str(text).unwrap();
            assert_eq!(parse::<Value>(text).unwrap(), expected, "{text}");
        }
    }

    #[test]
    fn malformed_text_and_other_shapes_are_refused() {
        for text in ["", "{", "{} {}", "nul", "[1,]"] {
            assert!(parse::<Value>(text).is_err(), "{text}");
        }
        assert!(parse::<Vec<Value>>("{}").is_err());
    }

    #[test]
    fn reserved_keys_are_refused_at_every_depth_with_and_without_escapes() {
        let escape = format!("{}u0024", '\\');
        for text in [
            r#"{"$serde_json::private::RawValue":"1"}"#,
            &format!(r#"{{"{escape}serde_json::private::RawValue":"1"}}"#),
            r#"{"$serde_json::private::Number":"1"}"#,
            &format!(r#"[{{"a":[{{"{escape}serde_json::private::Number":"1"}}]}}]"#),
        ] {
            assert!(parse::<Value>(text).is_err(), "{text}");
        }
    }

    #[test]
    fn nesting_hidden_in_raw_values_is_refused_on_a_small_stack() {
        let mut text = "1".to_owned();
        for _ in 0..12 {
            let quoted = serde_json::to_string(&text).unwrap();
            text = format!(
                "{}{{\"$serde_json::private::RawValue\":{quoted}}}{}",
                "[".repeat(100),
                "]".repeat(100)
            );
        }
        let refused = std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(move || parse::<Value>(&text).is_err())
            .unwrap()
            .join()
            .unwrap();
        assert!(refused);
    }
}
