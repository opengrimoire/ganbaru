//! Filtering a short list of names, such as the open tabs, with the rules place search matches by.

use crate::index::NavigationIndex;
use crate::places::{ClientPlace, NotesPlaces, PlaceKey, PlaceKind};
use crate::sessions::{MAX_ID_BYTES, MAX_QUERY_BYTES, MAX_TITLE_BYTES, NavigationError};
use serde::Deserialize;

/// Bounds on one filter request, far above the tabs a window holds.
pub const MAX_NAMED_ITEMS: usize = 1_000;
pub const MAX_NAMED_ITEM_ROUTE: usize = 8;

/// Something with a name to filter by, and the names of what holds it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedItem {
    pub id: String,
    pub title: String,
    /// Names of what holds it, outermost first. A word found only here ranks below one found in the title.
    #[serde(default)]
    pub route: Vec<String>,
}

/// The ids of the items `query` finds, best first. A query without words keeps every item in its order.
pub fn filter_names(items: &[NamedItem], query: &str) -> Result<Vec<String>, NavigationError> {
    validate(items, query)?;
    let mut places = Vec::new();
    for (position, item) in items.iter().enumerate() {
        let mut parent = None;
        for (depth, title) in item.route.iter().enumerate() {
            let id = format!("{position}/{depth}");
            let key = PlaceKey::new(PlaceKind::Group, &id).to_string();
            places.push(place(PlaceKind::Group, id, title, parent.replace(key)));
        }
        places.push(place(PlaceKind::App, item.id.clone(), &item.title, parent));
    }
    Ok(NavigationIndex::build(&places, &NotesPlaces::default(), &[]).matching_ids(query))
}

fn place(kind: PlaceKind, id: String, title: &str, parent: Option<String>) -> ClientPlace {
    ClientPlace {
        kind,
        id,
        title: title.to_owned(),
        parent,
        hosts: None,
        dimmed: false,
    }
}

fn validate(items: &[NamedItem], query: &str) -> Result<(), NavigationError> {
    if query.len() > MAX_QUERY_BYTES {
        return Err(NavigationError::InvalidRequest("query size"));
    }
    if items.len() > MAX_NAMED_ITEMS {
        return Err(NavigationError::InvalidRequest("too many names"));
    }
    let valid = items.iter().all(|item| {
        !item.id.is_empty()
            && item.id.len() <= MAX_ID_BYTES
            && item.route.len() <= MAX_NAMED_ITEM_ROUTE
            && std::iter::once(&item.title)
                .chain(&item.route)
                .all(|title| title.len() <= MAX_TITLE_BYTES)
    });
    if valid {
        Ok(())
    } else {
        Err(NavigationError::InvalidRequest("name size"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, title: &str, route: &[&str]) -> NamedItem {
        NamedItem {
            id: id.to_owned(),
            title: title.to_owned(),
            route: route.iter().map(|&name| name.to_owned()).collect(),
        }
    }

    fn tabs() -> Vec<NamedItem> {
        vec![
            item("notes", "Café roadmap", &["Reading", "Novel", "Notes"]),
            item("general", "#general", &["Novel", "Chat"]),
            item("novel", "Novel ideas", &["Garden", "Notes"]),
            item("general-2", "#general", &["Garden", "Chat"]),
        ]
    }

    fn found(query: &str) -> Vec<String> {
        filter_names(&tabs(), query).unwrap()
    }

    #[test]
    fn words_match_in_any_order_without_accents_and_with_typos() {
        assert_eq!(found("roadmap cafe"), ["notes"]);
        assert_eq!(found("raodmap"), ["notes"]);
        assert!(found("xylophone").is_empty());
    }

    #[test]
    fn channels_match_with_or_without_their_mark() {
        assert_eq!(found("#general"), ["general", "general-2"]);
        assert_eq!(found("general"), ["general", "general-2"]);
        assert_eq!(found("#"), ["general", "general-2"]);
    }

    #[test]
    fn the_route_tells_equal_names_apart_and_ranks_below_titles() {
        assert_eq!(found("garden general"), ["general-2"]);
        assert_eq!(found("novel")[0], "novel");
        assert_eq!(found("novel").len(), 3);
        assert_eq!(found("reading"), ["notes"]);
    }

    #[test]
    fn a_query_without_words_keeps_every_item_in_order() {
        assert_eq!(found("  "), ["notes", "general", "novel", "general-2"]);
    }

    #[test]
    fn requests_out_of_bounds_are_refused() {
        let refused = |items: Vec<NamedItem>, query: &str| filter_names(&items, query).is_err();
        assert!(refused(Vec::new(), &"x".repeat(MAX_QUERY_BYTES + 1)));
        assert!(refused(vec![item("", "x", &[])], "x"));
        assert!(refused(
            vec![item("a", "x", &["x"; MAX_NAMED_ITEM_ROUTE + 1])],
            "x"
        ));
        assert!(refused(vec![item("a", "x", &[]); MAX_NAMED_ITEMS + 1], "x"));
    }
}
