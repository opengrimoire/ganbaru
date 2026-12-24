use super::*;
use crate::places::{NotesDatabasePlace, NotesFolderPlace, NotesPagePlace};

fn client(kind: PlaceKind, id: &str, title: &str, parent: Option<&str>) -> ClientPlace {
    ClientPlace {
        kind,
        id: id.to_owned(),
        title: title.to_owned(),
        parent: parent.map(str::to_owned),
        hosts: None,
        dimmed: false,
    }
}

fn view(id: &str, title: &str, project: &str, hosts: Option<ContentView>) -> ClientPlace {
    ClientPlace {
        hosts,
        ..client(
            PlaceKind::View,
            id,
            title,
            Some(&format!("project:{project}")),
        )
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

/// A group holding a project whose notes sit three folders deep under its Notes view, beside a second project without
/// one, and a channel in the first project's Chat view.
fn sample() -> (Vec<ClientPlace>, NotesPlaces) {
    let client = vec![
        client(PlaceKind::Group, "g1", "Work", None),
        client(PlaceKind::Project, "p1", "Launch", Some("group:g1")),
        view("v-list", "List", "p1", None),
        view("v-notes", "Notes", "p1", Some(ContentView::Notes)),
        view("v-chat", "Chat", "p1", Some(ContentView::Chat)),
        client(PlaceKind::Project, "p2", "Garden", None),
        view("v-board", "Kanban", "p2", None),
        client(PlaceKind::Channel, "c1", "#planning", Some("view:v-chat")),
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
        databases: vec![
            NotesDatabasePlace {
                id: "d1".to_owned(),
                page_id: "n2".to_owned(),
                title: "Tasks".to_owned(),
            },
            NotesDatabasePlace {
                id: "d-gone".to_owned(),
                page_id: "missing".to_owned(),
                title: "Tasks lost".to_owned(),
            },
        ],
        untitled: "Sin título".to_owned(),
    };
    (client, notes)
}

fn index(weights: &[PlaceWeight]) -> NavigationIndex {
    let (client, notes) = sample();
    NavigationIndex::build(&client, &notes, weights)
}

fn keys(index: &NavigationIndex, query: &str) -> Vec<String> {
    let request = SearchRequest {
        query: query.to_owned(),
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

fn route(result: &SearchResult) -> Vec<&str> {
    result
        .route
        .iter()
        .map(|segment| segment.title.as_str())
        .collect()
}

#[test]
fn a_deep_note_is_reached_by_its_title_with_its_whole_route() {
    let found = find(&index(&[]), "cafe");
    assert_eq!(found.key, "page:n1");
    assert_eq!(
        route(&found),
        vec![
            "Work",
            "Launch",
            "Notes",
            "Research",
            "Interviews",
            "Spring"
        ]
    );
    assert_eq!(found.route[2].kind, PlaceKind::View);
    assert_eq!(found.project_id.as_deref(), Some("p1"));
    assert_eq!(found.highlights, vec![[0, 4]]);
}

#[test]
fn tokens_in_any_order_can_name_the_place_and_what_holds_it() {
    let index = index(&[]);
    assert_eq!(keys(&index, "spring cafe"), vec!["page:n1"]);
    assert_eq!(keys(&index, "cafe launch"), vec!["page:n1"]);
    assert!(keys(&index, "cafe garden").is_empty());
}

#[test]
fn route_words_the_query_matched_are_highlighted() {
    let found = find(&index(&[]), "cafe launch");
    assert_eq!(found.highlights, vec![[0, 4]]);
    let launch = found
        .route
        .iter()
        .find(|segment| segment.key == "project:p1")
        .unwrap();
    assert_eq!(launch.highlights, vec![[0, 6]]);
    assert!(
        found
            .route
            .iter()
            .filter(|segment| segment.key != "project:p1")
            .all(|segment| segment.highlights.is_empty())
    );
}

#[test]
fn a_channel_is_found_with_or_without_its_mark() {
    let index = index(&[]);
    assert_eq!(keys(&index, "#"), vec!["channel:c1"]);
    assert_eq!(keys(&index, "#plan"), vec!["channel:c1"]);
    assert_eq!(keys(&index, "planning")[0], "channel:c1");
    let found = find(&index, "#plan");
    assert_eq!(found.title, "#planning");
    assert_eq!(found.highlights, vec![[0, 5]]);
}

#[test]
fn a_word_with_a_typo_finds_places_only_when_no_title_contains_it() {
    let (client, mut notes) = sample();
    notes
        .pages
        .push(page("n-sprint", "p2", None, None, "Sprint"));
    let index = NavigationIndex::build(&client, &notes, &[]);
    let found = find(&index, "plannign");
    assert_eq!(found.key, "channel:c1");
    assert_eq!(found.highlights, vec![[1, 9]]);
    assert_eq!(keys(&index, "cafe lanuch"), vec!["page:n1"]);
    assert_eq!(keys(&index, "spring"), vec!["page:n1"]);
    assert_eq!(keys(&index, "sprimt")[0], "page:n-sprint");
    assert!(keys(&index, "cafe garden").is_empty());
}

#[test]
fn naming_a_project_lists_its_views_first_and_never_the_project() {
    let found = keys(&index(&[]), "launch");
    assert!(
        !found
            .iter()
            .any(|key| key.starts_with("project:") || key.starts_with("group:"))
    );
    assert_eq!(&found[..3], ["view:v-list", "view:v-notes", "view:v-chat"]);
    assert!(found.contains(&"page:n1".to_owned()));
}

#[test]
fn groups_projects_and_folders_are_never_results() {
    let index = index(&[]);
    for query in ["work", "garden", "research"] {
        assert!(
            keys(&index, query)
                .iter()
                .all(|key| !key.starts_with("group:")
                    && !key.starts_with("project:")
                    && !key.starts_with("folder:")),
            "{query}"
        );
    }
}

#[test]
fn an_app_area_is_a_destination_with_an_empty_route() {
    let (mut client, notes) = sample();
    client.push(self::client(PlaceKind::App, "calendar", "Calendar", None));
    let index = NavigationIndex::build(&client, &notes, &[]);
    let result = find(&index, "cal");
    assert_eq!(result.key, "app:calendar");
    assert!(result.route.is_empty());
    assert_eq!(result.project_id, None);
}

#[test]
fn a_title_match_ranks_above_a_route_match() {
    let (mut client, notes) = sample();
    client.push(view("v-launch", "Launch plan", "p2", None));
    let index = NavigationIndex::build(&client, &notes, &[]);
    assert_eq!(keys(&index, "launch")[0], "view:v-launch");
}

#[test]
fn notes_of_a_project_without_a_notes_view_hang_from_the_project() {
    let found = find(&index(&[]), "plant");
    assert_eq!(route(&found), vec!["Garden"]);
}

#[test]
fn a_database_is_found_on_its_page_and_one_without_a_page_stays_out() {
    let index = index(&[]);
    let found = find(&index, "tasks");
    assert_eq!(found.key, "database:d1");
    assert_eq!(
        found.route.last().map(|segment| segment.key.as_str()),
        Some("page:n2")
    );
    assert!(!keys(&index, "lost").contains(&"database:d-gone".to_owned()));
}

#[test]
fn places_without_a_title_are_found_and_shown_by_the_untitled_name() {
    let (client, mut notes) = sample();
    notes.pages.push(page("blank", "p2", None, None, "  "));
    notes
        .pages
        .push(page("inside", "p2", None, Some("blank"), "Seeds"));
    notes.databases.push(NotesDatabasePlace {
        id: "d-blank".to_owned(),
        page_id: "blank".to_owned(),
        title: String::new(),
    });
    let index = NavigationIndex::build(&client, &notes, &[]);
    let found = keys(&index, "sin titulo");
    assert!(found.contains(&"page:blank".to_owned()));
    assert!(found.contains(&"database:d-blank".to_owned()));
    let seeds = find(&index, "seeds");
    assert_eq!(route(&seeds), vec!["Garden", "Sin título"]);
    assert_eq!(find(&index, "sin").highlights, vec![[0, 3]]);
}

#[test]
fn places_of_unlisted_projects_stay_out() {
    let index = index(&[]);
    assert!(keys(&index, "secret").is_empty());
    assert!(!keys(&index, "plan").contains(&"page:hidden-page".to_owned()));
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
    assert!(loose.route.is_empty());
    assert_eq!(loose.project_id, None);
    assert_eq!(route(&find(&index, "filed")), vec!["Inbox"]);
}

#[test]
fn a_subpage_whose_parent_is_missing_hangs_from_its_notes_view() {
    let found = find(&index(&[]), "orphan");
    assert_eq!(route(&found), vec!["Work", "Launch", "Notes"]);
}

#[test]
fn an_exact_title_ranks_first_and_frecency_orders_equal_matches() {
    let plain = keys(&index(&[]), "plan");
    assert_eq!(plain[0], "page:n2");
    let used = keys(&index(&[weight("page:n4", 30.0)]), "pla");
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
fn an_empty_query_lists_the_recents_in_their_order() {
    let index = index(&[weight("page:n4", 9.0)]);
    let recents = |limit: Option<usize>| -> Vec<String> {
        let request = SearchRequest {
            recents: [
                "page:n1",
                "project:p2",
                "page:missing",
                "view:v-board",
                "page:n1",
                "page:n2",
            ]
            .map(str::to_owned)
            .to_vec(),
            limit,
            ..SearchRequest::default()
        };
        index
            .search(&request)
            .results
            .into_iter()
            .map(|result| result.key)
            .collect()
    };
    assert_eq!(recents(None), vec!["page:n1", "view:v-board", "page:n2"]);
    assert_eq!(recents(Some(2)), vec!["page:n1", "view:v-board"]);
    assert!(keys(&index, "").is_empty());
}

#[test]
fn places_of_a_dimmed_project_rank_below_equal_matches() {
    let (mut client, notes) = sample();
    client.push(ClientPlace {
        dimmed: true,
        ..client_place(PlaceKind::Project, "p3", "Old")
    });
    client.push(view("v-old", "Garden plan", "p3", None));
    client.push(client_place(PlaceKind::Project, "p4", "New"));
    client.push(view("v-new", "Garden plan", "p4", None));
    let index = NavigationIndex::build(&client, &notes, &[]);
    let found = keys(&index, "garden plan");
    assert_eq!(found[0], "view:v-new");
    assert!(
        index
            .search(&SearchRequest {
                query: "garden plan".to_owned(),
                ..SearchRequest::default()
            })
            .results
            .iter()
            .any(|result| result.key == "view:v-old" && result.dimmed)
    );
}

fn client_place(kind: PlaceKind, id: &str, title: &str) -> ClientPlace {
    client(kind, id, title, None)
}

#[test]
fn parent_cycles_are_cut_instead_of_looping() {
    let client = vec![client_place(PlaceKind::Project, "p1", "Launch")];
    let notes = NotesPlaces {
        pages: vec![
            page("a", "p1", None, Some("b"), "Alpha"),
            page("b", "p1", None, Some("a"), "Beta"),
        ],
        ..NotesPlaces::default()
    };
    let index = NavigationIndex::build(&client, &notes, &[]);
    assert_eq!(keys(&index, "alpha")[0], "page:a");
    assert_eq!(keys(&index, "beta")[0], "page:b");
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
            pages,
            ..NotesPlaces::default()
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
