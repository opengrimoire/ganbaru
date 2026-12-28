//! The component tree of an iCalendar file.

use serde_json::Value;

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
