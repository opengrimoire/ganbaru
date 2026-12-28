//! jCal (RFC 7265) text of components, properties, and values.

use serde_json::{Map, Value, json};

use super::component::{Component, Property};
use super::number::number_text;

/// The jCal text of a component's own name and properties, without its child components.
pub(super) fn component_jcal(component: &Component) -> String {
    let properties: Vec<Value> = component.properties.iter().map(property_jcal).collect();
    json!([component.name, properties, []]).to_string()
}

fn property_jcal(property: &Property) -> Value {
    let params: Map<String, Value> = property.params.iter().cloned().collect();
    let mut items = vec![
        Value::String(property.name.clone()),
        Value::Object(params),
        Value::String(property.value_type.clone()),
    ];
    items.extend(property.values.iter().cloned());
    Value::Array(items)
}

/// The text of one value: scalars as written, lists and objects as JSON.
pub(super) fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(
            number
                .as_f64()
                .map_or_else(|| number.to_string(), number_text),
        ),
        Value::Array(_) | Value::Object(_) => Some(value.to_string()),
    }
}
