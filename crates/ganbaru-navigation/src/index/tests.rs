use super::*;
use crate::places::{NotesFolderPlace, NotesPagePlace};

fn client(kind: PlaceKind, id: &str, title: &str, parent: Option<&str>) -> ClientPlace {
    ClientPlace {
        kind,
        id: id.to_owned(),
        title: title.to_owned(),
        parent: parent.map(str::to_owned),
        dimmed: false,
    }
}

fn folder(id: &str, project: &str, parent: Option<&str>, name: &str) -> NotesFolderPlace {
    NotesFolderPlace {
        id: id.to_owned(),
        project_id: Some(project.to_owned()),
        parent_folder_id: parent.map(str::to_owned),
        name: name.to_owned(),
    }
}

fn page(
    id: &str,
    project: &str,
    folder: Option<&str>,
    parent: Option<&str>,
    title: &str,
) -> NotesPagePlace {
    NotesPagePlace {
        id: id.to_owned(),
        project_id: Some(project.to_owned()),
        parent_page_id: parent.map(str::to_owned),
        folder_id: folder.map(str::to_owned),
        title: title.to_owned(),
    }
}

fn weight(key: &str, weight: f64) -> PlaceWeight {
    PlaceWeight {
        key: key.to_owned(),
        weight,
    }
}

/// A group holding a project whose notes sit three folders deep, beside a second project and a channel.
fn sample() -> (Vec<ClientPlace>, NotesPlaces) {
    let client = vec![
        client(PlaceKind::Kind, "calendar", "Calendar", None),
        client(PlaceKind::Kind, "notes", "Notes", None),
        client(PlaceKind::Group, "g1", "Work", None),
        client(PlaceKind::Project, "p1", "Launch", Some("group:g1")),
        client(PlaceKind::Project, "p2", "Garden", None),
        client(PlaceKind::Channel, "c1", "planning", Some("project:p1")),
    ];
    let notes = NotesPlaces {
        folders: vec![
            folder("f1", "p1", None, "Research"),
            folder("f2", "p1", Some("f1"), "Interviews"),
            folder("f3", "p1", Some("f2"), "Spring"),
            folder("hidden-folder", "p-hidden", None, "Secret"),
        ],
        pages: vec![
            page("n1", "p1", Some("f3"), None, "Café notes"),
            page("n2", "p1", None, None, "Plan"),
            page("n3", "p1", None, Some("n2"), "Planning details"),
            page("n4", "p2", None, None, "Plant care"),
            page("n5", "p1", None, Some("archived-parent"), "Orphan"),
            page("hidden-page", "p-hidden", None, None, "Plan secret"),
        ],
    };
    (client, notes)
}

fn index(weights: &[PlaceWeight]) -> NavigationIndex {
    let (client, notes) = sample();
    NavigationIndex::build(&client, &notes, weights)
}

fn keys(index: &NavigationIndex, query: &str, scope: Option<&str>) -> Vec<String> {
    let request = SearchRequest {
        query: query.to_owned(),
        scope: scope.map(str::to_owned),
        ..SearchRequest::default()
    };
    index
        .search(&request)
        .results
        .into_iter()
        .map(|result| result.key)
        .collect()
}

fn find(index: &NavigationIndex, query: &str) -> SearchResult {
    let request = SearchRequest {
        query: query.to_owned(),
        ..SearchRequest::default()
    };
    index.search(&request).results.remove(0)
}

#[test]
fn a_deep_note_is_reached_by_its_title_with_its_whole_path() {
    let found = find(&index(&[]), "cafe");
    assert_eq!(found.key, "page:n1");
    assert_eq!(
        found.path,
        vec!["Work", "Launch", "Research", "Interviews", "Spring"]
    );
    assert_eq!(found.project_id.as_deref(), Some("p1"));
    assert_eq!(found.highlights, vec![[0, 4]]);
}

#[test]
fn tokens_in_any_order_can_name_the_place_and_what_holds_it() {
    let index = index(&[]);
    assert_eq!(keys(&index, "spring cafe", None), vec!["page:n1"]);
    assert_eq!(keys(&index, "cafe launch", None), vec!["page:n1"]);
    assert!(keys(&index, "cafe garden", None).is_empty());
}

#[test]
fn a_token_must_match_the_title_itself() {
    // Every page of the project sits below "Launch", but only places whose own title matches are listed.
    assert_eq!(keys(&index(&[]), "launch", None), vec!["project:p1"]);
}

#[test]
fn places_of_unlisted_projects_stay_out() {
    let index = index(&[]);
    assert!(keys(&index, "secret", None).is_empty());
    assert!(!keys(&index, "plan", None).contains(&"page:hidden-page".to_owned()));
}

#[test]
fn a_page_without_a_project_is_found_at_the_root() {
    let (client, mut notes) = sample();
    notes.pages.push(NotesPagePlace {
        project_id: None,
        ..page("loose", "unused", None, None, "Loose idea")
    });
    notes.folders.push(NotesFolderPlace {
        project_id: None,
        ..folder("loose-folder", "unused", None, "Inbox")
    });
    notes.pages.push(NotesPagePlace {
        project_id: None,
        ..page("filed", "unused", Some("loose-folder"), None, "Filed idea")
    });
    let index = NavigationIndex::build(&client, &notes, &[]);

    let loose = find(&index, "loose");
    assert_eq!(loose.key, "page:loose");
    assert!(loose.path.is_empty());
    assert_eq!(loose.project_id, None);
    assert_eq!(find(&index, "filed").path, vec!["Inbox"]);
    assert_eq!(keys(&index, "idea", Some("folder:loose-folder")), vec!["page:filed"]);
}

#[test]
fn a_subpage_whose_parent_is_missing_hangs_from_its_project() {
    let found = find(&index(&[]), "orphan");
    assert_eq!(found.path, vec!["Work", "Launch"]);
}

#[test]
fn an_exact_title_ranks_first_and_frecency_orders_equal_matches() {
    let plain = keys(&index(&[]), "plan", None);
    assert_eq!(plain[0], "page:n2");
    let used = keys(&index(&[weight("page:n4", 30.0)]), "pla", None);
    assert_eq!(used[0], "page:n4");
}

#[test]
fn boosts_lift_what_was_picked_before_for_the_same_text() {
    let index = index(&[]);
    let request = SearchRequest {
        query: "pla".to_owned(),
        boosts: vec![weight("channel:c1", 5.0)],
        ..SearchRequest::default()
    };
    assert_eq!(index.search(&request).results[0].key, "channel:c1");
}

#[test]
fn app_kinds_lead_short_queries() {
    assert_eq!(keys(&index(&[]), "no", None)[0], "kind:notes");
}

#[test]
fn a_scope_limits_results_to_the_places_below_it() {
    let index = index(&[]);
    assert_eq!(keys(&index, "plan", Some("project:p2")), vec!["page:n4"]);
    let request = SearchRequest {
        query: "cafe".to_owned(),
        scope: Some("folder:f1".to_owned()),
        ..SearchRequest::default()
    };
    assert_eq!(
        index.search(&request).results[0].path,
        vec!["Interviews", "Spring"]
    );
}

#[test]
fn an_empty_query_in_a_scope_lists_its_children_in_a_stable_order() {
    let index = index(&[weight("page:n2", 9.0)]);
    assert_eq!(
        keys(&index, "", Some("project:p1")),
        vec!["folder:f1", "page:n5", "page:n2", "channel:c1"]
    );
    assert_eq!(keys(&index, " ", Some("group:g1")), vec!["project:p1"]);
}

#[test]
fn an_empty_query_outside_a_scope_lists_used_places_by_weight() {
    let index = index(&[
        weight("page:n1", 2.0),
        weight("project:p2", 5.0),
        weight("page:missing", 9.0),
    ]);
    assert_eq!(keys(&index, "", None), vec!["project:p2", "page:n1"]);
    assert!(keys(&super::NavigationIndex::default(), "", None).is_empty());
}

#[test]
fn a_missing_scope_is_reported() {
    let request = SearchRequest {
        query: "plan".to_owned(),
        scope: Some("folder:gone".to_owned()),
        ..SearchRequest::default()
    };
    let results = index(&[]).search(&request);
    assert!(results.scope_missing);
    assert!(results.results.is_empty());
}

#[test]
fn dimmed_places_rank_below_equal_matches() {
    let (mut client, notes) = sample();
    client.push(ClientPlace {
        dimmed: true,
        ..client_place(PlaceKind::Project, "p3", "Garden old")
    });
    client.push(client_place(PlaceKind::Project, "p4", "Garden new"));
    let index = NavigationIndex::build(&client, &notes, &[]);
    let found = keys(&index, "garden", None);
    assert_eq!(found[0], "project:p2");
    assert_eq!(found.last().map(String::as_str), Some("project:p3"));
}

fn client_place(kind: PlaceKind, id: &str, title: &str) -> ClientPlace {
    client(kind, id, title, None)
}

#[test]
fn has_children_marks_places_that_hold_others() {
    let index = index(&[]);
    assert!(find(&index, "research").has_children);
    assert!(find(&index, "planning details").has_children.eq(&false));
    assert!(find(&index, "work").has_children);
}

#[test]
fn parent_cycles_are_cut_instead_of_looping() {
    let client = vec![client_place(PlaceKind::Project, "p1", "Launch")];
    let notes = NotesPlaces {
        folders: Vec::new(),
        pages: vec![
            page("a", "p1", None, Some("b"), "Alpha"),
            page("b", "p1", None, Some("a"), "Beta"),
        ],
    };
    let index = NavigationIndex::build(&client, &notes, &[]);
    assert_eq!(keys(&index, "alpha", None), vec!["page:a"]);
    assert_eq!(keys(&index, "beta", None), vec!["page:b"]);
}

#[test]
fn results_respect_the_limit() {
    let client = vec![client_place(PlaceKind::Project, "p1", "Launch")];
    let pages = (0..100)
        .map(|number| {
            page(
                &format!("n{number}"),
                "p1",
                None,
                None,
                &format!("Note {number}"),
            )
        })
        .collect();
    let index = NavigationIndex::build(
        &client,
        &NotesPlaces {
            folders: Vec::new(),
            pages,
        },
        &[],
    );
    let request = SearchRequest {
        query: "note".to_owned(),
        limit: Some(5),
        ..SearchRequest::default()
    };
    let results = index.search(&request).results;
    assert_eq!(results.len(), 5);
    assert_eq!(results[0].key, "page:n0");
}
