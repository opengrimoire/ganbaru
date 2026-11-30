//! Canonical JSON for merged text.

use serde_json::{Map, Value};

use super::AbstainReason;

/// Encodes a value with object keys sorted.
///
/// `serde_json` keeps insertion order in builds where a dependency enables `preserve_order` and
/// sorts otherwise, so its own encoding is not the same on every device. Fractional numbers are
/// refused because their parsing also depends on enabled features; no text field uses one.
pub(super) fn canonical_json(value: &Value) -> Result<String, AbstainReason> {
    let mut output = String::new();
    write_value(value, &mut output)?;
    Ok(output)
}

/// [`canonical_json`] of an object.
pub(super) fn canonical_object(object: &Map<String, Value>) -> Result<String, AbstainReason> {
    let mut output = String::new();
    write_object(object, &mut output)?;
    Ok(output)
}

fn write_value(value: &Value, output: &mut String) -> Result<(), AbstainReason> {
    match value {
        Value::Number(number) if !number.is_i64() && !number.is_u64() => {
            return Err(AbstainReason::Malformed);
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            output.push_str(&value.to_string());
        }
        Value::Array(items) => {
            output.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_value(item, output)?;
            }
            output.push(']');
        }
        Value::Object(object) => write_object(object, output)?,
    }
    Ok(())
}

fn write_object(object: &Map<String, Value>, output: &mut String) -> Result<(), AbstainReason> {
    let mut entries: Vec<_> = object.iter().collect();
    entries.sort_unstable_by_key(|(key, _)| *key);
    output.push('{');
    for (index, (key, value)) in entries.into_iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        output.push_str(&Value::String(key.clone()).to_string());
        output.push(':');
        write_value(value, output)?;
    }
    output.push('}');
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_sorted_at_every_depth() {
        let value: Value =
            serde_json::from_str(r#"{"b":[{"z":1,"a":"q\"\n"}],"a":{"d":null,"c":true}}"#).unwrap();
        assert_eq!(
            canonical_json(&value).unwrap(),
            r#"{"a":{"c":true,"d":null},"b":[{"a":"q\"\n","z":1}]}"#
        );
    }

    #[test]
    fn fractional_numbers_are_refused() {
        let value: Value = serde_json::from_str(r#"[{"a":1.5}]"#).unwrap();
        assert_eq!(canonical_json(&value), Err(AbstainReason::Malformed));
    }
}
