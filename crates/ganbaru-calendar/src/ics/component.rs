//! The component tree of an iCalendar file.

use serde_json::Value;

use super::values::default_type;

/// One component with its properties and child components in source order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Component {
    /// Lowercase component name.
    pub(super) name: String,
    pub(super) properties: Vec<Property>,
    pub(super) components: Vec<Component>,
}

/// One property with decoded parameters and values.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Property {
    /// Lowercase property name.
    pub(super) name: String,
    /// Lowercase parameter names with their values, without `VALUE`.
    pub(super) params: Vec<(String, Value)>,
    /// Lowercase value type.
    pub(super) value_type: String,
    /// Decoded values in the jCal (RFC 7265) representation.
    pub(super) values: Vec<Value>,
}

impl Component {
    /// Opens an empty component.
    pub(super) fn new(name: String) -> Self {
        Self {
            name,
            ..Self::default()
        }
    }

    /// Appends a property with one value of the default type.
    pub(super) fn add(&mut self, name: &str, value: impl Into<Value>) {
        self.properties.push(Property::of(name, value));
    }

    /// Appends a property when it has a value.
    pub(super) fn add_some(&mut self, name: &str, value: Option<impl Into<Value>>) {
        if let Some(value) = value {
            self.add(name, value);
        }
    }

    /// The first property with this lowercase name.
    pub(super) fn first(&self, name: &str) -> Option<&Property> {
        self.properties
            .iter()
            .find(|property| property.name == name)
    }

    /// Every property with this lowercase name.
    pub(super) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Property> {
        self.properties
            .iter()
            .filter(move |property| property.name == name)
    }

    /// The first value of a property as text.
    pub(super) fn text(&self, name: &str) -> Option<String> {
        self.first(name).and_then(Property::text)
    }
}

impl Property {
    /// A property without parameters.
    pub(super) fn new(name: &str, value_type: &str, values: Vec<Value>) -> Self {
        Self {
            name: name.to_string(),
            params: Vec::new(),
            value_type: value_type.to_string(),
            values,
        }
    }

    /// A property with one value of the default type.
    pub(super) fn of(name: &str, value: impl Into<Value>) -> Self {
        Self::new(name, default_type(name), vec![value.into()])
    }

    /// The first value of a parameter.
    pub(super) fn param(&self, name: &str) -> Option<&str> {
        let (_, value) = self.params.iter().find(|(key, _)| key == name)?;
        match value {
            Value::Array(values) => values.first().and_then(Value::as_str),
            value => value.as_str(),
        }
    }

    /// The first value as text.
    pub(super) fn text(&self) -> Option<String> {
        self.values.first().and_then(super::jcal::value_text)
    }
}
