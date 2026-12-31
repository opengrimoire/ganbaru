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

/// Reads a stored jCal component. Malformed properties and child components are left out.
pub(super) fn read_component(jcal: &Value) -> Option<Component> {
    let [name, properties, components, ..] = jcal.as_array()?.as_slice() else {
        return None;
    };
    Some(Component {
        name: name.as_str()?.to_lowercase(),
        properties: properties
            .as_array()?
            .iter()
            .filter_map(read_property)
            .collect(),
        components: components
            .as_array()?
            .iter()
            .filter_map(read_component)
            .collect(),
    })
}

fn read_property(jcal: &Value) -> Option<Property> {
    let [name, params, value_type, values @ ..] = jcal.as_array()?.as_slice() else {
        return None;
    };
    Some(Property {
        name: name.as_str()?.to_lowercase(),
        params: params
            .as_object()?
            .iter()
            .map(|(name, value)| (name.to_lowercase(), value.clone()))
            .collect(),
        value_type: value_type.as_str()?.to_lowercase(),
        values: values.to_vec(),
    })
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
