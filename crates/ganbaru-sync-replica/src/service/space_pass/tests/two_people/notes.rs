//! Two people sharing Notes: Alice shares one page with its subpages, or one folder, and Bob
//! joins through the same mailbox and checkpoint flow as a project. Content written through the
//! Notes write paths moves both ways within what each grant allows, comments carry the person
//! who wrote them, writes outside a grant never land on the other replica, and nothing about
//! the pages, databases, project, or person name outside the share reaches Bob's vault or the
//! shared space's sealed operations.

use super::*;
use ganbaru_sync::manifest::vault::notes::{PAGES_TABLE, page_group};
use ganbaru_sync_contracts::{RowKey, ScopeRoot};
use serde::de::DeserializeOwned;
use serde_json::json;

const ROOT_PAGE: &str = "00000000-0000-4000-8000-00000000a001";
const SUB_PAGE: &str = "00000000-0000-4000-8000-00000000a002";
const PRIVATE_PAGE: &str = "00000000-0000-4000-8000-00000000a003";
const ROOT_BLOCK: &str = "00000000-0000-4000-8000-00000000b001";
const SUB_BLOCK: &str = "00000000-0000-4000-8000-00000000b002";
const LATE_PAGE: &str = "00000000-0000-4000-8000-00000000a004";
const LATE_BLOCK: &str = "00000000-0000-4000-8000-00000000b004";
const PRIVATE_BLOCK: &str = "00000000-0000-4000-8000-00000000b003";
const SHARED_DATABASE: &str = "00000000-0000-4000-8000-00000000d001";
const SHARED_SOURCE: &str = "00000000-0000-4000-8000-00000000e001";
const SHARED_VIEW: &str = "00000000-0000-4000-8000-00000000f001";
const PRIVATE_DATABASE: &str = "00000000-0000-4000-8000-00000000d002";
const PRIVATE_SOURCE: &str = "00000000-0000-4000-8000-00000000e002";
const PRIVATE_VIEW: &str = "00000000-0000-4000-8000-00000000f002";
const SHARED_ROW: &str = "00000000-0000-4000-8000-00000000c001";
const SHARED_ROW_BLOCK: &str = "00000000-0000-4000-8000-00000000c101";
const PRIVATE_ROW: &str = "00000000-0000-4000-8000-00000000c002";
const PRIVATE_ROW_BLOCK: &str = "00000000-0000-4000-8000-00000000c102";
const ALICE_COMMENT: &str = "00000000-0000-4000-8000-0000000c0001";
const BOB_COMMENT: &str = "00000000-0000-4000-8000-0000000c0002";
const BOB_REPLY: &str = "00000000-0000-4000-8000-0000000c0003";
const FORGED_COMMENT: &str = "00000000-0000-4000-8000-0000000c0004";
const ALICE_SUGGESTION: &str = "00000000-0000-4000-8000-0000000c0101";
const BOB_SUGGESTION: &str = "00000000-0000-4000-8000-0000000c0102";
const NOTES_PROJECT: &str = "notes-project";
const SHARED_FOLDER: &str = "00000000-0000-4000-8000-0000000f0001";
const SUB_FOLDER: &str = "00000000-0000-4000-8000-0000000f0002";
const PRIVATE_FOLDER: &str = "00000000-0000-4000-8000-0000000f0003";

/// Text in the shared page itself, which Bob must receive: the positive control of every scan.
const SHARED_MARKER: &str = "SHARED-BODY-MARKER-41c9";
/// Titles, names, and text of rows outside the share.
const PRIVATE_MARKERS: [&str; 6] = [
    "PRIVATE-PAGE-MARKER-7f3a",
    "PRIVATE-DATABASE-MARKER-2b81",
    "PRIVATE-PROPERTY-MARKER-93de",
    "PRIVATE-ROW-MARKER-5c07",
    "PRIVATE-FOLDER-MARKER-d4e2",
    "PRIVATE-PROJECT-MARKER-08aa",
];
/// The display name Alice's profile holds.
const PERSON_MARKER: &str = "ALICE-NAME-MARKER-6e15";

/// A Notes write request, built from the JSON a command receives.
fn request<T: DeserializeOwned>(value: serde_json::Value) -> T {
    serde_json::from_value(value).expect("notes request")
}

fn text(content: &str) -> serde_json::Value {
    json!({
        "type": "text",
        "text": { "content": content, "link": null },
        "annotations": {
            "bold": false, "italic": false, "strikethrough": false,
            "underline": false, "code": false, "color": "default"
        },
        "plain_text": content,
        "href": null
    })
}

fn link(content: &str, page_id: &str) -> serde_json::Value {
    let url = format!("http://localhost:1420/?view=notes#notes?page={page_id}");
    let mut value = text(content);
    value["text"]["link"] = json!({ "url": url });
    value["href"] = json!(url);
    value
}

fn page_mention(page_id: &str) -> serde_json::Value {
    json!({
        "type": "mention",
        "mention": { "type": "page", "page": { "id": page_id } },
        "annotations": {
            "bold": false, "italic": false, "strikethrough": false,
            "underline": false, "code": false, "color": "default"
        },
        "plain_text": "",
        "href": format!("http://localhost:1420/?view=notes#notes?page={page_id}")
    })
}

fn database_mention(database_id: &str) -> serde_json::Value {
    let mut value = page_mention(database_id);
    value["mention"] = json!({ "type": "database", "database": { "id": database_id } });
    value
}

async fn set_paragraph(device: &Device, block: &str, rich_text: Vec<serde_json::Value>) {
    if let Err(error) = ganbaru_notes::writes::update_block(
        &device.pool,
        block,
        request(json!({
            "type": "paragraph",
            "paragraph": { "rich_text": rich_text, "color": "default" }
        })),
    )
    .await
    {
        panic!("update block {block}: {error}");
    }
}

async fn plain_text(device: &Device, block: &str) -> Option<String> {
    sqlx::query_scalar("SELECT plain_text FROM notes_blocks WHERE id = ?")
        .bind(block)
        .fetch_optional(&device.pool)
        .await
        .expect("read block text")
}

async fn create_page(
    device: &Device,
    page: &str,
    block: &str,
    title: &str,
    parent: serde_json::Value,
) {
    ganbaru_notes::writes::create_page(
        &device.pool,
        request(json!({
            "id": page,
            "title": title,
            "parent": parent,
            "first_block_id": block,
            "after_block_id": null,
            "properties": null
        })),
    )
    .await
    .expect("create page");
}

async fn create_database(
    device: &Device,
    (database, source, view): (&str, &str, &str),
    title: &str,
    page: &str,
    after: &str,
) {
    ganbaru_notes::databases::create_database(
        &device.pool,
        request(json!({
            "id": database,
            "data_source_id": source,
            "view_id": view,
            "title": title,
            "parent": { "type": "page_id", "page_id": page },
            "after_block_id": after,
            "replace_block_id": null,
            "icon": null,
            "cover": null
        })),
    )
    .await
    .expect("create database");
}

async fn create_row(device: &Device, source: &str, row: &str, block: &str, title: &str) {
    ganbaru_notes::data_sources::rows::create_data_source_row_page(
        &device.pool,
        source,
        request(json!({ "id": row, "title": title, "first_block_id": block, "properties": null })),
    )
    .await
    .expect("create database row");
}

/// Sets the profile name every comment Alice writes could carry.
async fn name_person(device: &Device, name: &str) {
    sqlx::query(
        "INSERT OR REPLACE INTO vault_preferences (key, value, updated_at) VALUES (?, ?, ?)",
    )
    .bind(ganbaru_notes::local_user::PROFILE_DISPLAY_NAME_PREFERENCE_KEY)
    .bind(json!(name).to_string())
    .bind(TIMESTAMP)
    .execute(&device.pool)
    .await
    .expect("name the person");
}

/// Alice's private page, beside the share: its title, a database with a named property and a
/// titled row, all of which stay on her vault.
async fn add_private_page(device: &Device) {
    create_page(
        device,
        PRIVATE_PAGE,
        PRIVATE_BLOCK,
        PRIVATE_MARKERS[0],
        json!({ "type": "workspace", "workspace": true }),
    )
    .await;
    set_paragraph(device, PRIVATE_BLOCK, vec![text(PRIVATE_MARKERS[0])]).await;
    create_database(
        device,
        (PRIVATE_DATABASE, PRIVATE_SOURCE, PRIVATE_VIEW),
        PRIVATE_MARKERS[1],
        PRIVATE_PAGE,
        PRIVATE_BLOCK,
    )
    .await;
    ganbaru_notes::data_sources::schema::update_data_source_schema(
        &device.pool,
        PRIVATE_SOURCE,
        None,
        None,
        request(json!({ "properties": {
            "Name": { "id": "title", "name": "Name", "type": "title", "title": {} },
            PRIVATE_MARKERS[2]: {
                "id": "private_text", "name": PRIVATE_MARKERS[2], "type": "rich_text", "rich_text": {}
            }
        }})),
    )
    .await
    .expect("name a private property");
    create_row(
        device,
        PRIVATE_SOURCE,
        PRIVATE_ROW,
        PRIVATE_ROW_BLOCK,
        PRIVATE_MARKERS[3],
    )
    .await;
}

/// The shared page's content: a root that mentions and links the private page, names the
/// private database, and holds a database whose relation points at the private one, plus a
/// subpage. `parent` places the root.
async fn add_shared_page(device: &Device, parent: serde_json::Value) {
    create_page(device, ROOT_PAGE, ROOT_BLOCK, "Shared root", parent).await;
    set_paragraph(
        device,
        ROOT_BLOCK,
        vec![
            text(&format!("Shared notes {SHARED_MARKER} see ")),
            page_mention(PRIVATE_PAGE),
            text(" and "),
            link("the plan", PRIVATE_PAGE),
            text(" in "),
            database_mention(PRIVATE_DATABASE),
        ],
    )
    .await;
    create_page(
        device,
        SUB_PAGE,
        SUB_BLOCK,
        "Shared subpage",
        json!({ "type": "page_id", "page_id": ROOT_PAGE }),
    )
    .await;
    create_database(
        device,
        (SHARED_DATABASE, SHARED_SOURCE, SHARED_VIEW),
        "Shared tasks",
        ROOT_PAGE,
        ROOT_BLOCK,
    )
    .await;
    ganbaru_notes::data_sources::schema::update_data_source_schema(
        &device.pool,
        SHARED_SOURCE,
        None,
        None,
        request(json!({ "properties": {
            "Name": { "id": "title", "name": "Name", "type": "title", "title": {} },
            "Link": {
                "id": "out_relation", "name": "Link", "type": "relation",
                "relation": { "data_source_id": PRIVATE_SOURCE }
            }
        }})),
    )
    .await
    .expect("relate the shared database");
    create_row(
        device,
        SHARED_SOURCE,
        SHARED_ROW,
        SHARED_ROW_BLOCK,
        "Shared row",
    )
    .await;
    ganbaru_notes::data_sources::layouts::table::update_data_source_row_property(
        &device.pool,
        SHARED_SOURCE,
        SHARED_ROW,
        request(json!({ "property_id": "out_relation", "value": [PRIVATE_ROW] })),
    )
    .await
    .expect("relate a shared row to a private one");
}

/// Alice with a named profile, her private page, and the content `add` writes.
async fn alice_with<F, Fut>(network: &Network, relay: &TestRelay, add: F) -> Person
where
    F: FnOnce(Device) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let alice = Person::new(network, relay, ALICE, ALICE_SEED, ALICE_VAULT).await;
    name_person(&alice.device, PERSON_MARKER).await;
    add_private_page(&alice.device).await;
    add(alice.device.clone()).await;
    alice.device.pass().await;
    alice
}

/// Alice founds a shared space over `root` with the released shareable kinds.
async fn share(alice: Person, kind: ScopeKind, key: &str) -> Inviter {
    let answer = alice
        .device
        .runtime
        .request_shared_space(ScopeRoot {
            kind,
            key: RowKey::new(key).expect("row key"),
        })
        .expect("request shared space");
    alice.device.pass().await;
    let charter = answer
        .await
        .expect("founding answered")
        .expect("found shared space");
    Inviter {
        alice,
        charter,
        // A page share runs under the released list; a folder share opens only its own kind.
        scopes: if ShareableScopes::released().allows(kind) {
            ShareableScopes::released()
        } else {
            ShareableScopes::for_tests(&[kind])
        },
        relay: None,
    }
}

/// Bob joins as [`enroll`] leaves him and his join pass imports the checkpoint.
async fn join_notes(
    inviter: &Inviter,
    bob: &mut Person,
    relay: &TestRelay,
    capabilities: Capabilities,
) -> Issued {
    let issued = enroll(inviter, bob, relay, capabilities).await;
    let id = issued.invitation.invitation.id;
    settle_until(&inviter.alice, bob, "the join", || async {
        matches!(join_status(bob, &id).await, JoinStatus::Joined { .. })
    })
    .await;
    issued
}

/// Runs a few passes on both devices, for writes that must never arrive.
async fn settle(alice: &Person, bob: &Person) {
    for _ in 0..3 {
        bob.device.pass().await;
        alice.device.pass().await;
    }
}

fn holds_marker(bytes: &[u8], marker: &str) -> bool {
    bytes
        .windows(marker.len())
        .any(|window| window == marker.as_bytes())
}

/// The tables of `pool` with a row that holds `marker` in any column, as text or inside a blob.
async fn tables_holding(pool: &SqlitePool, marker: &str) -> Vec<String> {
    let tables: Vec<(String, String)> = sqlx::query_as(
        "SELECT name, COALESCE(sql, '') FROM sqlite_master
         WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'",
    )
    .fetch_all(pool)
    .await
    .expect("list tables");
    let virtual_tables: Vec<&str> = tables
        .iter()
        .filter(|(_, sql)| sql.to_uppercase().starts_with("CREATE VIRTUAL"))
        .map(|(name, _)| name.as_str())
        .collect();
    let hex: String = marker.bytes().map(|byte| format!("{byte:02X}")).collect();
    let mut holding = Vec::new();
    for (table, _) in &tables {
        if virtual_tables
            .iter()
            .any(|name| table == name || table.starts_with(&format!("{name}_")))
        {
            continue;
        }
        let columns: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT name FROM pragma_table_info('{table}')"
        )))
        .fetch_all(pool)
        .await
        .expect("list columns");
        let row_text = columns
            .iter()
            .map(|column| {
                format!(
                    "CASE typeof(\"{column}\") WHEN 'blob' THEN hex(\"{column}\")
                     ELSE COALESCE(CAST(\"{column}\" AS TEXT), '') END"
                )
            })
            .collect::<Vec<_>>()
            .join(" || '|' || ");
        let found: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM \"{table}\"
             WHERE instr({row_text}, ?1) > 0 OR instr({row_text}, ?2) > 0"
        )))
        .bind(marker)
        .bind(&hex)
        .fetch_one(pool)
        .await
        .expect("scan table");
        if found > 0 {
            holding.push(table.clone());
        }
    }
    holding
}

/// Invariants 1 and 12: every sealed operation of the shared space on Alice's device, and every
/// row of Bob's vault (the imported checkpoint and every answer he stored), holds the shared
/// page's own text and none of the private titles, names, or the person name.
async fn assert_nothing_private_leaves(
    alice: &Person,
    bob: &Person,
    space: SpaceId,
    private: &[&str],
) {
    let envelopes: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT envelope FROM sync_ops WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_all(&alice.device.pool)
            .await
            .expect("read the shared space's operations");
    assert!(
        envelopes
            .iter()
            .any(|envelope| holds_marker(envelope, SHARED_MARKER)),
        "the scan finds the shared page's own text in its sealed operations"
    );
    assert!(
        !tables_holding(&bob.device.pool, SHARED_MARKER)
            .await
            .is_empty(),
        "the scan finds the shared page's own text in Bob's vault"
    );
    for marker in private.iter().copied().chain([PERSON_MARKER]) {
        assert!(
            !envelopes
                .iter()
                .any(|envelope| holds_marker(envelope, marker)),
            "a sealed operation of the shared space holds {marker}"
        );
        assert_eq!(
            tables_holding(&bob.device.pool, marker).await,
            Vec::<String>::new(),
            "Bob's vault holds {marker}"
        );
        assert!(
            !tables_holding(&alice.device.pool, marker).await.is_empty(),
            "Alice keeps {marker} on her own vault"
        );
    }
}

/// Alice removes Bob from `space` with her device key.
async fn remove(alice: &Person, bob: &Person, issued: &Issued, space: SpaceId) {
    let device = alice.device_key();
    let remove = sign_device_proposal(
        &Proposal {
            space,
            charter: issued.invitation.invitation.charter_digest(),
            author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
            created_at_ms: now_ms(),
            entry: Entry::PersonRemove(PersonRemove {
                person_key: bob.key().public_key(),
            }),
        },
        &device,
    )
    .expect("sign person removal");
    alice.sequence(remove).await;
    assert!(!alice.access(space, &bob.key().public_key()).await.member);
}

async fn comment(
    device: &Device,
    id: &str,
    parent_block: Option<&str>,
    discussion: Option<&str>,
    words: &str,
) {
    ganbaru_notes::comments::create_comment(
        &device.pool,
        request(json!({
            "id": id,
            "parent": parent_block.map(|block| json!({ "type": "block_id", "block_id": block })),
            "discussion_id": discussion,
            "anchor": null,
            "rich_text": [text(words)],
            "attachments": null
        })),
    )
    .await
    .expect("comment");
}

/// The key the comment `person` writes with request id `unique` is stored under.
fn comment_key(person: &Person, unique: &str) -> String {
    ganbaru_notes::creator_keys::mint(
        ganbaru_notes::creator_keys::COMMENT_KEY_PREFIX,
        &person.key().public_key().contact_id(),
        unique,
    )
    .expect("a comment key")
}

async fn comment_author(device: &Device, id: &str) -> Option<String> {
    sqlx::query_scalar("SELECT created_by FROM notes_comments WHERE id = ?")
        .bind(id)
        .fetch_optional(&device.pool)
        .await
        .expect("read comment author")
}

async fn thread_of(device: &Device, comment: &str) -> String {
    sqlx::query_scalar("SELECT thread_id FROM notes_comments WHERE id = ?")
        .bind(comment)
        .fetch_one(&device.pool)
        .await
        .expect("read comment thread")
}

#[test]
fn notes_page_share_edits_comments_both_ways_leaks_nothing_and_purges_on_removal() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let alice = alice_with(&network, &relay, |device| async move {
            add_shared_page(&device, json!({ "type": "workspace", "workspace": true })).await;
        })
        .await;
        let inviter = share(alice, ScopeKind::NotesPage, ROOT_PAGE).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_NOTES, Capabilities::COMMENT]);
        let issued = join_notes(&inviter, &mut bob, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let alice_id = alice.key().public_key().contact_id();
        let bob_id = bob.key().public_key().contact_id();
        let (alice_comment, bob_reply) = (
            comment_key(alice, ALICE_COMMENT),
            comment_key(&bob, BOB_REPLY),
        );

        // Bob holds the subtree, its database and row, and nothing outside it.
        for (table, id) in [
            ("notes_pages", ROOT_PAGE),
            ("notes_pages", SUB_PAGE),
            ("notes_pages", SHARED_ROW),
            ("notes_databases", SHARED_DATABASE),
        ] {
            assert_eq!(
                bob.device.count(table, id).await,
                1,
                "Bob holds {table} {id}"
            );
        }
        for (table, id) in [
            ("notes_pages", PRIVATE_PAGE),
            ("notes_pages", PRIVATE_ROW),
            ("notes_databases", PRIVATE_DATABASE),
        ] {
            assert_eq!(
                bob.device.count(table, id).await,
                0,
                "Bob lacks {table} {id}"
            );
        }
        assert_nothing_private_leaves(alice, &bob, space, &PRIVATE_MARKERS[..4]).await;

        // Both edit a different block of the share, and each sees the other's edit.
        set_paragraph(
            &alice.device,
            ROOT_BLOCK,
            vec![text("Alice edits the root")],
        )
        .await;
        set_paragraph(&bob.device, SUB_BLOCK, vec![text("Bob edits the subpage")]).await;
        settle_until(alice, &bob, "both edits crossing", || async {
            plain_text(&bob.device, ROOT_BLOCK).await.as_deref() == Some("Alice edits the root")
                && plain_text(&alice.device, SUB_BLOCK).await.as_deref()
                    == Some("Bob edits the subpage")
        })
        .await;

        // A thread runs both ways, and each comment names the person who wrote it.
        comment(
            &alice.device,
            ALICE_COMMENT,
            Some(ROOT_BLOCK),
            None,
            "Alice asks",
        )
        .await;
        settle_until(alice, &bob, "Alice's comment reaching Bob", || async {
            bob.device
                .count("notes_comments", alice_comment.as_str())
                .await
                == 1
        })
        .await;
        let thread = thread_of(&bob.device, &alice_comment).await;
        comment(&bob.device, BOB_REPLY, None, Some(&thread), "Bob answers").await;
        settle_until(alice, &bob, "Bob's reply reaching Alice", || async {
            alice
                .device
                .count("notes_comments", bob_reply.as_str())
                .await
                == 1
        })
        .await;
        for device in [&alice.device, &bob.device] {
            assert_eq!(
                comment_author(device, &alice_comment).await,
                Some(alice_id.clone())
            );
            assert_eq!(
                comment_author(device, &bob_reply).await,
                Some(bob_id.clone())
            );
        }

        // Editing below the root needs `edit_notes`; trashing the root needs `manage_space`,
        // which Bob lacks, so his seal denies the trash and it stays on his own device.
        ganbaru_notes::writes::trash_page(&bob.device.pool, ROOT_PAGE, true)
            .await
            .expect("an unguarded client trashes the root locally");
        settle_until(alice, &bob, "Bob's seal denying the trash", || async {
            let denied: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sync_denied_edits WHERE table_id = ? AND row_key = ?",
            )
            .bind(i64::from(
                ganbaru_sync::manifest::vault::notes::PAGES_TABLE.0,
            ))
            .bind(ROOT_PAGE)
            .fetch_one(&bob.device.pool)
            .await
            .expect("read denied edits");
            denied == 1
        })
        .await;
        settle(alice, &bob).await;
        let in_trash: i64 = sqlx::query_scalar("SELECT in_trash FROM notes_pages WHERE id = ?")
            .bind(ROOT_PAGE)
            .fetch_one(&alice.device.pool)
            .await
            .expect("read the root");
        assert_eq!(
            in_trash, 0,
            "a trash without manage_space never lands on Alice's root"
        );
        // The cascaded trash of the root's blocks is an edit, which Can edit allows.
        let block_in_trash: i64 =
            sqlx::query_scalar("SELECT in_trash FROM notes_blocks WHERE id = ?")
                .bind(ROOT_BLOCK)
                .fetch_one(&alice.device.pool)
                .await
                .expect("read the root block");
        assert_eq!(
            block_in_trash, 1,
            "an editor may trash the blocks below the root"
        );
        assert_nothing_private_leaves(alice, &bob, space, &PRIVATE_MARKERS[..4]).await;

        // Once removed, Bob gets no new operation and purges every row of the share.
        remove(alice, &bob, &issued, space).await;
        create_page(
            &alice.device,
            LATE_PAGE,
            LATE_BLOCK,
            "Alice writes after removal",
            json!({ "type": "page_id", "page_id": ROOT_PAGE }),
        )
        .await;
        alice.device.pass().await;
        let removed_at = network.dials().len();
        let mut purged = false;
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            alice.device.pass().await;
            assert_eq!(
                network
                    .dials_by(&bob.device, removed_at)
                    .iter()
                    .map(Dial::ops)
                    .sum::<usize>(),
                0,
                "Alice's listener sent the removed person operations"
            );
            assert_eq!(
                bob.device.count("notes_pages", LATE_PAGE).await,
                0,
                "a page Alice adds after the removal never reaches Bob"
            );
            if !holds(&bob, space).await {
                purged = true;
                break;
            }
        }
        assert!(purged, "Bob never purged the space");
        assert_eq!(
            join_status(&bob, &issued.invitation.invitation.id).await,
            JoinStatus::Ended(JoinEnd::Removed)
        );
        for (table, id) in [
            ("notes_pages", ROOT_PAGE),
            ("notes_pages", SUB_PAGE),
            ("notes_pages", SHARED_ROW),
            ("notes_blocks", ROOT_BLOCK),
            ("notes_databases", SHARED_DATABASE),
            ("notes_comments", alice_comment.as_str()),
            ("notes_comments", bob_reply.as_str()),
        ] {
            assert_eq!(
                bob.device.count(table, id).await,
                0,
                "Bob purged {table} {id}"
            );
        }
        assert_eq!(
            alice
                .device
                .count("notes_comments", bob_reply.as_str())
                .await,
            1
        );
        assert!(holds(&bob, SpaceId::personal(BOB_VAULT)).await);
    });
}

/// Can comment allows comments under the commenter's own name only: block edits, a comment
/// forged in Alice's name, an edit of Alice's comment, and a move of her thread's anchor never
/// land on her replica, while an honest reply after them still does.
#[test]
fn notes_page_commenter_writes_only_its_own_comments() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let alice = alice_with(&network, &relay, |device| async move {
            add_shared_page(&device, json!({ "type": "workspace", "workspace": true })).await;
        })
        .await;
        ganbaru_notes::comments::create_comment(
            &alice.device.pool,
            request(json!({
                "id": ALICE_COMMENT,
                "parent": { "type": "block_id", "block_id": ROOT_BLOCK },
                "discussion_id": null,
                "anchor": {
                    "start": 0, "end": 6, "text": "Shared", "prefix": "", "suffix": " notes"
                },
                "rich_text": [text("Alice asks")],
                "attachments": null
            })),
        )
        .await
        .expect("an anchored comment");
        let inviter = share(alice, ScopeKind::NotesPage, ROOT_PAGE).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        join_notes(&inviter, &mut bob, &relay, Capabilities::COMMENT).await;
        let alice = &inviter.alice;
        let alice_id = alice.key().public_key().contact_id();
        let bob_id = bob.key().public_key().contact_id();
        let (alice_comment, bob_reply) = (
            comment_key(alice, ALICE_COMMENT),
            comment_key(&bob, BOB_REPLY),
        );
        assert_eq!(bob.device.count("notes_comments", &alice_comment).await, 1);
        let thread = thread_of(&bob.device, &alice_comment).await;
        let original = plain_text(&alice.device, ROOT_BLOCK).await;

        // An unguarded client writes past its grant.
        set_paragraph(&bob.device, ROOT_BLOCK, vec![text("Bob rewrites the root")]).await;
        sqlx::query(
            "INSERT INTO notes_comments (id, thread_id, rich_text, plain_text, created_by)
             VALUES (?, ?, ?, 'Not from Alice', ?)",
        )
        .bind(FORGED_COMMENT)
        .bind(&thread)
        .bind(json!([text("Not from Alice")]).to_string())
        .bind(&alice_id)
        .execute(&bob.device.pool)
        .await
        .expect("forge a reply in Alice's name");
        sqlx::query(
            "UPDATE notes_comments SET rich_text = ?, plain_text = 'Alice agrees' WHERE id = ?",
        )
        .bind(json!([text("Alice agrees")]).to_string())
        .bind(&alice_comment)
        .execute(&bob.device.pool)
        .await
        .expect("edit Alice's comment");
        settle(alice, &bob).await;
        sqlx::query(
            "UPDATE notes_comment_thread_anchors
             SET start_offset = 7, end_offset = 12, anchor_text = 'notes', prefix_text = 'Shared '
             WHERE thread_id = ?",
        )
        .bind(&thread)
        .execute(&bob.device.pool)
        .await
        .expect("move Alice's anchor");

        // An honest reply after the refused writes still reaches Alice.
        comment(&bob.device, BOB_REPLY, None, Some(&thread), "Bob answers").await;
        settle_until(alice, &bob, "Bob's honest reply reaching Alice", || async {
            alice.device.count("notes_comments", &bob_reply).await == 1
        })
        .await;
        settle(alice, &bob).await;
        assert_eq!(
            comment_author(&alice.device, &bob_reply).await,
            Some(bob_id)
        );
        assert_eq!(
            plain_text(&alice.device, ROOT_BLOCK).await,
            original,
            "a commenter edits no block"
        );
        assert_eq!(
            comment_author(&alice.device, FORGED_COMMENT).await,
            None,
            "a comment in another person's name never lands"
        );
        let alice_words: String =
            sqlx::query_scalar("SELECT plain_text FROM notes_comments WHERE id = ?")
                .bind(&alice_comment)
                .fetch_one(&alice.device.pool)
                .await
                .expect("read Alice's comment");
        assert_eq!(alice_words, "Alice asks", "a comment stays its author's");
        let anchor: (i64, i64, String) = sqlx::query_as(
            "SELECT start_offset, end_offset, anchor_text FROM notes_comment_thread_anchors
             WHERE thread_id = ?",
        )
        .bind(&thread)
        .fetch_one(&alice.device.pool)
        .await
        .expect("read the anchor");
        assert_eq!(
            anchor,
            (0, 6, "Shared".to_string()),
            "only the thread's creator or an editor moves its anchor"
        );
    });
}

/// The Create of `id` in `table` that a writer of `device` sealed in `space`.
async fn sealed_create(
    device: &Device,
    space: SpaceId,
    table: ganbaru_sync_contracts::TableId,
    id: &str,
) -> ganbaru_sync_contracts::Change {
    let envelopes: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT envelope FROM sync_ops WHERE space_id = ? ORDER BY seq")
            .bind(space.as_bytes().as_slice())
            .fetch_all(&device.pool)
            .await
            .expect("read operations");
    envelopes
        .iter()
        .filter_map(|bytes| {
            ganbaru_sync_contracts::Envelope::decode(bytes)
                .ok()?
                .operation()
                .ok()
        })
        .filter_map(|operation| match operation.content {
            ganbaru_sync_contracts::Content::Changes(changes) => Some(changes),
            _ => None,
        })
        .flatten()
        .find(|change| {
            change.table == table
                && change.row.as_str() == id
                && change.action == ganbaru_sync_contracts::ChangeAction::Create
        })
        .expect("the sealed Create")
}

/// The newest operation `writer` sealed in `space` on `device`, with its sequence.
async fn last_operation(
    device: &Device,
    space: SpaceId,
    writer: ganbaru_sync_contracts::WriterId,
) -> (u64, Vec<u8>) {
    let (seq, envelope): (i64, Vec<u8>) = sqlx::query_as(
        "SELECT seq, envelope FROM sync_ops WHERE space_id = ? AND writer_id = ?
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .fetch_one(&device.pool)
    .await
    .expect("read the writer's last operation");
    (u64::try_from(seq).expect("sequence"), envelope)
}

/// A modified client that saw Alice's comment sends its Create again in Bob's name with Bob's
/// words, sealed by Bob's own writer: Alice's replica holds it and keeps the comment as she
/// wrote it.
#[test]
fn notes_forged_create_of_a_seen_comment_is_held() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let alice = alice_with(&network, &relay, |device| async move {
            add_shared_page(&device, json!({ "type": "workspace", "workspace": true })).await;
        })
        .await;
        comment(
            &alice.device,
            ALICE_COMMENT,
            Some(ROOT_BLOCK),
            None,
            "Alice asks",
        )
        .await;
        let inviter = share(alice, ScopeKind::NotesPage, ROOT_PAGE).await;
        let space = inviter.space();
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        join_notes(&inviter, &mut bob, &relay, Capabilities::COMMENT).await;
        let alice = &inviter.alice;
        let (alice_comment, bob_reply) = (
            comment_key(alice, ALICE_COMMENT),
            comment_key(&bob, BOB_REPLY),
        );

        // Bob's honest reply reaches Alice, so his last operation saw her comment.
        let thread = thread_of(&bob.device, &alice_comment).await;
        comment(&bob.device, BOB_REPLY, None, Some(&thread), "Bob answers").await;
        settle_until(alice, &bob, "Bob's honest reply reaching Alice", || async {
            alice.device.count("notes_comments", &bob_reply).await == 1
        })
        .await;
        settle(alice, &bob).await;

        let held = forged_create_is_held(
            alice,
            &bob,
            space,
            Forged::Comment,
            &alice_comment,
            Dated::Now,
        )
        .await;
        assert_eq!(
            held.kept,
            format!("Alice asks:{}", alice.key().public_key().contact_id())
        );
    });
}

/// A creator-bound Notes row Alice creates, which Bob's modified client creates again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Forged {
    Comment,
    Thread,
    Suggestion,
}

impl Forged {
    fn table(self) -> ganbaru_sync_contracts::TableId {
        use ganbaru_sync::manifest::vault::notes::{
            COMMENTS_TABLE, SUGGESTIONS_TABLE, THREADS_TABLE,
        };
        match self {
            Self::Comment => COMMENTS_TABLE,
            Self::Thread => THREADS_TABLE,
            Self::Suggestion => SUGGESTIONS_TABLE,
        }
    }

    /// The columns Bob rewrites: his name where the row names its creator, and his own
    /// content, which for a thread is another parent.
    fn rewrite(self, bob_id: &str) -> Vec<(&'static str, ganbaru_sync_contracts::Field)> {
        use ganbaru_sync_contracts::Field;
        match self {
            Self::Comment => vec![
                ("created_by", Field::Text(bob_id.to_owned())),
                ("plain_text", Field::Text(BOB_REWRITE.to_owned())),
            ],
            Self::Thread => vec![
                ("parent_type", Field::Text("page_id".to_owned())),
                ("parent_page_id", Field::Text(ROOT_PAGE.to_owned())),
                ("parent_block_id", Field::Null),
            ],
            Self::Suggestion => vec![
                ("created_by", Field::Text(bob_id.to_owned())),
                ("proposed_text", Field::Text(BOB_REWRITE.to_owned())),
            ],
        }
    }

    /// The columns a forgery rewrites, of the row `id` on `device`, as text.
    async fn kept(self, device: &Device, id: &str) -> Option<String> {
        let sql = match self {
            Self::Comment => {
                "SELECT plain_text || ':' || created_by FROM notes_comments WHERE id = ?"
            }
            Self::Thread => {
                "SELECT parent_type || ':' || coalesce(parent_page_id, '') || ':'
                     || coalesce(parent_block_id, '')
                 FROM notes_comment_threads WHERE id = ?"
            }
            Self::Suggestion => {
                "SELECT proposed_text || ':' || created_by FROM notes_suggestions WHERE id = ?"
            }
        };
        sqlx::query_scalar(sql)
            .bind(id)
            .fetch_optional(&device.pool)
            .await
            .expect("read the forged row")
    }
}

/// The clock a forged Create claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dated {
    /// The clock Bob's writer ticks to now.
    Now,
    /// A clock before every operation of the space, so before the original Create.
    Backdated,
}

/// Content Bob's forgeries write in place of Alice's.
const BOB_REWRITE: &str = "Bob rewrites";

/// A forged Create one replica holds: the sealed operation, where it sits in Bob's lane, and
/// the row as it stayed.
struct Held {
    operation: Vec<u8>,
    writer: ganbaru_sync_contracts::WriterId,
    seq: u64,
    kept: String,
}

/// Bob's writer sends Alice's sealed Create of the `forged` row `id` again, rewritten in Bob's
/// name, chained after Bob's newest operation in `space` and dated as `dated` says. Asserts
/// Alice's replica holds it and keeps the row as she wrote it.
async fn forged_create_is_held(
    alice: &Person,
    bob: &Person,
    space: SpaceId,
    forged: Forged,
    id: &str,
    dated: Dated,
) -> Held {
    let bob_id = bob.key().public_key().contact_id();
    let ctx = SpaceContext {
        space,
        person_key: alice.key().public_key(),
    };
    let before = forged.kept(&alice.device, id).await.expect("Alice's row");
    let original = sealed_create(&alice.device, space, forged.table(), id).await;
    let engine = Engine::vault();
    let table = engine
        .manifest()
        .table(forged.table())
        .expect("the forged row's table");
    let change = ganbaru_sync::test_support::rewritten(table, original, &forged.rewrite(&bob_id));
    let writer = {
        let mut state = bob.device.state.lock().await;
        let space = state.spaces.states.get_mut(&space);
        space
            .and_then(|space| space.writer.as_mut())
            .expect("Bob's shared writer")
            .id()
    };
    let (seq, previous) = last_operation(&bob.device, space, writer).await;
    let revision = {
        let mut conn = acquire(&bob.device.pool).await.expect("connection");
        engine
            .authorization(&mut conn, &ctx)
            .await
            .expect("authorization")
            .expect("the space has a log")
            .revision
    };
    let operation = {
        let mut state = bob.device.state.lock().await;
        let writer = state
            .spaces
            .states
            .get_mut(&space)
            .and_then(|space| space.writer.as_mut())
            .expect("Bob's shared writer");
        let content = ganbaru_sync_contracts::Content::Changes(vec![change]);
        match dated {
            Dated::Now => ganbaru_sync::test_support::seal_after(
                &previous,
                writer.local().key,
                content,
                revision,
                crate::now_ms().expect("clock"),
            ),
            Dated::Backdated => ganbaru_sync::test_support::seal_at(
                &previous,
                writer.local().key,
                content,
                revision,
                ganbaru_sync_contracts::Hlc::new(1, 0),
            ),
        }
    };

    store_forged(&alice.device, &ctx, &operation).await;
    for _ in 0..3 {
        alice.device.pass().await;
    }
    assert_eq!(
        op_state(&alice.device, space, writer, seq + 1).await,
        "held",
        "Alice's replica holds the forged Create of the {forged:?}"
    );
    let kept = forged.kept(&alice.device, id).await.expect("Alice's row");
    assert_eq!(kept, before, "the {forged:?} stays as Alice wrote it");
    Held {
        operation,
        writer,
        seq: seq + 1,
        kept,
    }
}

/// Stores the forged `operation` on `device` as received from its writer.
async fn store_forged(device: &Device, ctx: &SpaceContext, operation: &[u8]) {
    let mut conn = acquire(&device.pool).await.expect("connection");
    let stored = Engine::vault()
        .store(&mut conn, ctx, operation, crate::now_ms().expect("clock"))
        .await
        .expect("store the forged operation");
    assert!(
        matches!(stored, ganbaru_sync::StoreOutcome::Stored { .. }),
        "{stored:?}"
    );
}

/// The state of the operation `seq` of `writer` in `space` on `device`.
async fn op_state(
    device: &Device,
    space: SpaceId,
    writer: ganbaru_sync_contracts::WriterId,
    seq: u64,
) -> String {
    sqlx::query_scalar(
        "SELECT state FROM sync_ops WHERE space_id = ? AND writer_id = ? AND seq = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .bind(i64::try_from(seq).expect("sequence"))
    .fetch_one(&device.pool)
    .await
    .expect("read the forged operation")
}

/// Alice creates the `forged` row through the Notes write paths while Bob's device runs no
/// pass, and returns its id.
async fn alice_creates(alice: &Person, forged: Forged) -> String {
    match forged {
        Forged::Comment | Forged::Thread => {
            comment(
                &alice.device,
                ALICE_COMMENT,
                Some(ROOT_BLOCK),
                None,
                "Alice asks",
            )
            .await;
            let comment = comment_key(alice, ALICE_COMMENT);
            if forged == Forged::Comment {
                comment
            } else {
                thread_of(&alice.device, &comment).await
            }
        }
        Forged::Suggestion => suggest(alice, ALICE_SUGGESTION, "Alice's notes").await,
    }
}

/// `person` suggests `proposed` for the first word of the shared root block with request id
/// `unique`, and returns the suggestion's key.
async fn suggest(person: &Person, unique: &str, proposed: &str) -> String {
    ganbaru_notes::suggestions::create_suggestion(
        &person.device.pool,
        request(json!({
            "id": unique,
            "block_id": ROOT_BLOCK,
            "range_start": 0,
            "range_end": 6,
            "original_text": "Shared",
            "proposed_text": proposed,
            "prefix": "",
            "suffix": " notes"
        })),
    )
    .await
    .expect("suggest");
    ganbaru_notes::creator_keys::mint(
        ganbaru_notes::creator_keys::SUGGESTION_KEY_PREFIX,
        &person.key().public_key().contact_id(),
        unique,
    )
    .expect("a suggestion key")
}

/// A modified client that never received Alice's `forged` row sends a Create of it in Bob's
/// name, dated as `dated` says, so the forgery leaves her creation out. The row's key commits
/// to Alice, so Alice's replica holds it, and so does Bob's own replica, which stores it before
/// Alice's original arrives; Bob then receives the row as she wrote it. Bob's honest row of the
/// same kind lands first, so the hold is not a refusal of every Create of the kind.
async fn unseen_forgery_is_held(forged: Forged, dated: Dated) {
    let relay = start_relay().await;
    let network = Network::default();
    let alice = alice_with(&network, &relay, |device| async move {
        add_shared_page(&device, json!({ "type": "workspace", "workspace": true })).await;
    })
    .await;
    let inviter = share(alice, ScopeKind::NotesPage, ROOT_PAGE).await;
    let space = inviter.space();
    let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
    join_notes(&inviter, &mut bob, &relay, Capabilities::COMMENT).await;
    let alice = &inviter.alice;

    // Bob's honest row of the same kind reaches Alice, so Bob's writer has an operation to
    // chain after.
    let honest = match forged {
        Forged::Comment | Forged::Thread => {
            comment(&bob.device, BOB_COMMENT, Some(ROOT_BLOCK), None, "Bob asks").await;
            let comment = comment_key(&bob, BOB_COMMENT);
            if forged == Forged::Comment {
                comment
            } else {
                thread_of(&bob.device, &comment).await
            }
        }
        Forged::Suggestion => suggest(&bob, BOB_SUGGESTION, "Bob's notes").await,
    };
    settle_until(alice, &bob, "Bob's honest row reaching Alice", || async {
        forged.kept(&alice.device, &honest).await.is_some()
    })
    .await;
    settle(alice, &bob).await;

    let id = alice_creates(alice, forged).await;
    for _ in 0..2 {
        alice.device.pass().await;
    }
    assert_eq!(forged.kept(&bob.device, &id).await, None);
    let held = forged_create_is_held(alice, &bob, space, forged, &id, dated).await;

    // The forgery reaches Bob's own replica before Alice's original does.
    let bob_ctx = SpaceContext {
        space,
        person_key: bob.key().public_key(),
    };
    store_forged(&bob.device, &bob_ctx, &held.operation).await;
    settle_until(alice, &bob, "Alice's row reaching Bob", || async {
        forged.kept(&bob.device, &id).await.is_some()
    })
    .await;
    assert_eq!(
        op_state(&bob.device, space, held.writer, held.seq).await,
        "held",
        "Bob's replica holds the forged Create of the {forged:?}"
    );
    assert_eq!(forged.kept(&bob.device, &id).await, Some(held.kept));
}

#[test]
fn notes_forged_create_of_an_unseen_comment_is_held() {
    block_on(|| unseen_forgery_is_held(Forged::Comment, Dated::Now));
}

#[test]
fn notes_backdated_forged_create_of_an_unseen_comment_is_held() {
    block_on(|| unseen_forgery_is_held(Forged::Comment, Dated::Backdated));
}

#[test]
fn notes_forged_create_of_an_unseen_thread_is_held() {
    block_on(|| unseen_forgery_is_held(Forged::Thread, Dated::Now));
}

#[test]
fn notes_backdated_forged_create_of_an_unseen_thread_is_held() {
    block_on(|| unseen_forgery_is_held(Forged::Thread, Dated::Backdated));
}

#[test]
fn notes_forged_create_of_an_unseen_suggestion_is_held() {
    block_on(|| unseen_forgery_is_held(Forged::Suggestion, Dated::Now));
}

#[test]
fn notes_backdated_forged_create_of_an_unseen_suggestion_is_held() {
    block_on(|| unseen_forgery_is_held(Forged::Suggestion, Dated::Backdated));
}

/// A shared folder, opened only for tests, carries its pages to a person without the project
/// but not the folders themselves, and a viewer's comment never lands; the project, a sibling
/// folder, and the private page stay home.
#[test]
fn notes_folder_share_carries_pages_but_not_folders_to_a_viewer_and_leaks_nothing() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let alice = alice_with(&network, &relay, |device| async move {
            device.add_project(NOTES_PROJECT, 0).await;
            sqlx::query("UPDATE projects SET name = ? WHERE id = ?")
                .bind(PRIVATE_MARKERS[5])
                .bind(NOTES_PROJECT)
                .execute(&device.pool)
                .await
                .expect("name the project");
            for (id, parent, name) in [
                (SHARED_FOLDER, None, "Shared folder"),
                (SUB_FOLDER, Some(SHARED_FOLDER), "Shared subfolder"),
                (PRIVATE_FOLDER, None, PRIVATE_MARKERS[4]),
            ] {
                ganbaru_notes::folders::create_folder(
                    &device.pool,
                    request(json!({
                        "id": id, "project_id": NOTES_PROJECT,
                        "parent_folder_id": parent, "name": name
                    })),
                )
                .await
                .expect("create folder");
            }
            add_shared_page(&device, json!({ "type": "workspace", "workspace": true })).await;
            sqlx::query("UPDATE notes_pages SET project_id = ?, folder_id = ? WHERE id = ?")
                .bind(NOTES_PROJECT)
                .bind(SUB_FOLDER)
                .bind(ROOT_PAGE)
                .execute(&device.pool)
                .await
                .expect("file the page in the subfolder");
        })
        .await;
        let inviter = share(alice, ScopeKind::NotesFolder, SHARED_FOLDER).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        join_notes(&inviter, &mut bob, &relay, Capabilities::NONE).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        settle(alice, &bob).await;
        for (table, id) in [("notes_pages", ROOT_PAGE), ("notes_pages", SUB_PAGE)] {
            assert_eq!(
                bob.device.count(table, id).await,
                1,
                "Bob holds {table} {id}"
            );
        }
        // A folder row needs its project, which no space carries, so the shared folders reach
        // Bob's merge state but never his folder list. This is why folders are not shareable.
        for (table, id) in [
            ("notes_folders", SHARED_FOLDER),
            ("notes_folders", SUB_FOLDER),
            ("projects", NOTES_PROJECT),
            ("notes_folders", PRIVATE_FOLDER),
            ("notes_pages", PRIVATE_PAGE),
        ] {
            assert_eq!(
                bob.device.count(table, id).await,
                0,
                "Bob lacks {table} {id}"
            );
        }
        assert_nothing_private_leaves(alice, &bob, space, &PRIVATE_MARKERS).await;

        // A viewer's comment stays on its own device.
        comment(
            &bob.device,
            BOB_COMMENT,
            Some(SUB_BLOCK),
            None,
            "A viewer comments",
        )
        .await;
        set_paragraph(&alice.device, SUB_BLOCK, vec![text("Alice keeps writing")]).await;
        settle_until(alice, &bob, "Alice's edit reaching the viewer", || async {
            plain_text(&bob.device, SUB_BLOCK).await.as_deref() == Some("Alice keeps writing")
        })
        .await;
        settle(alice, &bob).await;
        assert_eq!(
            alice
                .device
                .count("notes_comments", &comment_key(&bob, BOB_COMMENT))
                .await,
            0
        );
    });
}

/// Another project of Alice's, outside every share.
const OTHER_PROJECT: &str = "notes-other-project";

/// Bob's writer in `space` seals a write of `group` of [`ROOT_PAGE`] holding `field` after
/// `chain`, the operation it forged last, or else after his newest operation there, and Alice's
/// replica stores it and runs a few passes. Returns the state the operation ends in on her
/// replica.
async fn forge_page_write(
    alice: &Person,
    bob: &Person,
    space: SpaceId,
    chain: &mut Option<Vec<u8>>,
    group: ganbaru_sync_contracts::GroupId,
    field: ganbaru_sync_contracts::Field,
) -> String {
    let change = ganbaru_sync_contracts::Change {
        table: PAGES_TABLE,
        row: RowKey::new(ROOT_PAGE).expect("row key"),
        action: ganbaru_sync_contracts::ChangeAction::Write,
        groups: vec![ganbaru_sync_contracts::GroupValue::new(
            PAGES_TABLE,
            group,
            ganbaru_sync_contracts::Value::new(vec![field]).expect("the value fits"),
        )],
        replaced_by: None,
        cause: None,
    };
    forge_page_change(alice, bob, space, chain, change).await
}

/// Bob's writer in `space` seals `change` after `chain`, the operation it forged last, or else
/// after his newest operation there. Alice's replica stores the operation and runs a few
/// passes. Returns the state the operation ends in on Alice's replica.
async fn forge_page_change(
    alice: &Person,
    bob: &Person,
    space: SpaceId,
    chain: &mut Option<Vec<u8>>,
    change: ganbaru_sync_contracts::Change,
) -> String {
    let ctx = SpaceContext {
        space,
        person_key: alice.key().public_key(),
    };
    let engine = Engine::vault();
    let writer = {
        let mut state = bob.device.state.lock().await;
        state
            .spaces
            .states
            .get_mut(&space)
            .and_then(|space| space.writer.as_mut())
            .expect("Bob's shared writer")
            .id()
    };
    let previous = match chain.take() {
        Some(previous) => previous,
        None => last_operation(&bob.device, space, writer).await.1,
    };
    let revision = {
        let mut conn = acquire(&bob.device.pool).await.expect("connection");
        engine
            .authorization(&mut conn, &ctx)
            .await
            .expect("authorization")
            .expect("the space has a log")
            .revision
    };
    let operation = {
        let mut state = bob.device.state.lock().await;
        let writer = state
            .spaces
            .states
            .get_mut(&space)
            .and_then(|space| space.writer.as_mut())
            .expect("Bob's shared writer");
        ganbaru_sync::test_support::seal_after(
            &previous,
            writer.local().key,
            ganbaru_sync_contracts::Content::Changes(vec![change]),
            revision,
            crate::now_ms().expect("clock"),
        )
    };
    store_forged(&alice.device, &ctx, &operation).await;
    for _ in 0..3 {
        alice.device.pass().await;
    }
    let state = sqlx::query_scalar("SELECT state FROM sync_ops WHERE envelope = ?")
        .bind(operation.as_slice())
        .fetch_one(&alice.device.pool)
        .await
        .expect("read the forged operation");
    *chain = Some(operation);
    state
}

/// The project `device` files [`ROOT_PAGE`] in.
async fn page_project(device: &Device) -> Option<String> {
    sqlx::query_scalar("SELECT project_id FROM notes_pages WHERE id = ?")
        .bind(ROOT_PAGE)
        .fetch_one(&device.pool)
        .await
        .expect("read the page's project")
}

/// The title `device` holds for [`ROOT_PAGE`].
async fn page_title(device: &Device) -> String {
    sqlx::query_scalar("SELECT title FROM notes_pages WHERE id = ?")
        .bind(ROOT_PAGE)
        .fetch_one(&device.pool)
        .await
        .expect("read the page's title")
}

/// How many writes to [`ROOT_PAGE`] in `space` Alice's replica denied.
async fn page_denials(alice: &Person, space: SpaceId) -> i64 {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sync_denied_edits
         WHERE space_id = ? AND table_id = ? AND row_key = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(i64::from(PAGES_TABLE.0))
    .bind(ROOT_PAGE)
    .fetch_one(&alice.device.pool)
    .await
    .expect("read denied edits");
    count
}

/// A modified client of a person with full access to a shared page files the page in another
/// project of Alice's, outside the share, or takes it out of its project: neither lands, as
/// only the owner moves a row between projects through a space that holds no project.
#[test]
fn notes_page_share_member_cannot_move_the_page_to_another_project() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let alice = alice_with(&network, &relay, |device| async move {
            device.add_project(NOTES_PROJECT, 0).await;
            device.add_project(OTHER_PROJECT, 1).await;
            add_shared_page(&device, json!({ "type": "workspace", "workspace": true })).await;
            sqlx::query("UPDATE notes_pages SET project_id = ? WHERE id = ?")
                .bind(NOTES_PROJECT)
                .bind(ROOT_PAGE)
                .execute(&device.pool)
                .await
                .expect("file the page in the project");
        })
        .await;
        let inviter = share(alice, ScopeKind::NotesPage, ROOT_PAGE).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        join_notes(&inviter, &mut bob, &relay, Capabilities::ALL).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        settle(alice, &bob).await;
        assert_eq!(bob.device.count("notes_pages", ROOT_PAGE).await, 1);
        assert_eq!(page_project(&bob.device).await, None);

        // The same forged path carries a write Bob's grant allows.
        let mut chain = None;
        let state = forge_page_write(
            alice,
            &bob,
            space,
            &mut chain,
            page_group::TITLE,
            ganbaru_sync_contracts::Field::Text("Retitled".to_owned()),
        )
        .await;
        assert_eq!(state, "applied");
        assert_eq!(page_denials(alice, space).await, 0);
        assert_eq!(page_title(&alice.device).await, "Retitled");

        // Each forged operation continues the one before, so once Alice holds one, the later
        // one waits behind it and never applies either.
        let mut blocked = false;
        for project in [
            ganbaru_sync_contracts::Field::Text(OTHER_PROJECT.to_owned()),
            ganbaru_sync_contracts::Field::Null,
        ] {
            let state = forge_page_write(
                alice,
                &bob,
                space,
                &mut chain,
                page_group::PROJECT,
                project.clone(),
            )
            .await;
            assert!(
                refused(&state, blocked),
                "Alice's replica does not hold the move to {project:?}: {state}"
            );
            blocked |= state == "held";
            assert_eq!(
                page_project(&alice.device).await.as_deref(),
                Some(NOTES_PROJECT),
                "the page stays in its project after the move to {project:?}, {state}"
            );
        }
    });
}

/// Alice's Create of [`ROOT_PAGE`], from whichever space sealed it, with `group` written as
/// `fields`.
async fn recreated_root(
    alice: &Person,
    group: ganbaru_sync_contracts::GroupId,
    fields: Vec<ganbaru_sync_contracts::Field>,
) -> ganbaru_sync_contracts::Change {
    let envelopes: Vec<Vec<u8>> = sqlx::query_scalar("SELECT envelope FROM sync_ops ORDER BY seq")
        .fetch_all(&alice.device.pool)
        .await
        .expect("read operations");
    let mut change = envelopes
        .iter()
        .filter_map(|bytes| {
            ganbaru_sync_contracts::Envelope::decode(bytes)
                .ok()?
                .operation()
                .ok()
        })
        .filter_map(|operation| match operation.content {
            ganbaru_sync_contracts::Content::Changes(changes) => Some(changes),
            _ => None,
        })
        .flatten()
        .find(|change| {
            change.table == PAGES_TABLE
                && change.row.as_str() == ROOT_PAGE
                && change.action == ganbaru_sync_contracts::ChangeAction::Create
        })
        .expect("Alice sealed the page's Create");
    let value = ganbaru_sync_contracts::GroupValue::new(
        PAGES_TABLE,
        group,
        ganbaru_sync_contracts::Value::new(fields).expect("the value fits"),
    );
    change.groups.retain(|written| written.group != group);
    change.groups.push(value);
    change.groups.sort_by_key(|written| written.group);
    change
}

/// The `archived` and `in_trash` flags `device` holds for [`ROOT_PAGE`].
async fn page_put_away(device: &Device) -> (i64, i64) {
    sqlx::query_as("SELECT archived, in_trash FROM notes_pages WHERE id = ?")
        .bind(ROOT_PAGE)
        .fetch_one(&device.pool)
        .await
        .expect("read the page's lifecycle")
}

/// Alice's page filed in her project and shared with Bob holding `capabilities`, settled.
async fn shared_with(
    network: &Network,
    relay: &TestRelay,
    capabilities: Capabilities,
) -> (Inviter, Person) {
    let alice = alice_with(network, relay, |device| async move {
        device.add_project(NOTES_PROJECT, 0).await;
        add_shared_page(&device, json!({ "type": "workspace", "workspace": true })).await;
        sqlx::query("UPDATE notes_pages SET project_id = ? WHERE id = ?")
            .bind(NOTES_PROJECT)
            .bind(ROOT_PAGE)
            .execute(&device.pool)
            .await
            .expect("file the page in the project");
    })
    .await;
    let inviter = share(alice, ScopeKind::NotesPage, ROOT_PAGE).await;
    let mut bob = Person::new(network, relay, BOB, BOB_SEED, BOB_VAULT).await;
    join_notes(&inviter, &mut bob, relay, capabilities).await;
    settle(&inviter.alice, &bob).await;
    (inviter, bob)
}

/// The editor capabilities of a shared page.
fn editor() -> Capabilities {
    ganbaru_sync_contracts::AccessLevel::CanEdit.capabilities()
}

/// A modified client of Bob holding `capabilities` recreates the shared root page under no
/// project, with a later clock than Alice's, as the first operation of its chain. Returns the
/// state the operation ends in on Alice's replica and the project her page keeps.
async fn recreate_without_project(capabilities: Capabilities) -> (String, Option<String>) {
    let relay = start_relay().await;
    let network = Network::default();
    let (inviter, bob) = shared_with(&network, &relay, capabilities).await;
    let alice = &inviter.alice;
    let change = recreated_root(
        alice,
        page_group::PROJECT,
        vec![ganbaru_sync_contracts::Field::Null],
    )
    .await;
    let state = forge_page_change(alice, &bob, inviter.space(), &mut None, change).await;
    (state, page_project(&alice.device).await)
}

#[test]
fn notes_page_editor_cannot_take_the_page_out_of_its_project_by_recreating_it() {
    block_on(|| async {
        let (state, project) = recreate_without_project(editor()).await;
        assert_eq!(state, "held");
        assert_eq!(project.as_deref(), Some(NOTES_PROJECT), "{state}");
    });
}

#[test]
fn notes_page_full_access_member_cannot_take_the_page_out_of_its_project_by_recreating_it() {
    block_on(|| async {
        let (state, project) = recreate_without_project(Capabilities::ALL).await;
        assert_eq!(state, "held");
        assert_eq!(project.as_deref(), Some(NOTES_PROJECT), "{state}");
    });
}

/// A modified client of an editor recreates the shared root page archived, with a later clock
/// than Alice's, as the first operation of its chain: Alice's page stays open.
#[test]
fn notes_page_editor_cannot_archive_the_page_by_recreating_it() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob) = shared_with(&network, &relay, editor()).await;
        let alice = &inviter.alice;
        let change = recreated_root(
            alice,
            page_group::ARCHIVED,
            vec![ganbaru_sync_contracts::Field::Integer(1)],
        )
        .await;
        let state = forge_page_change(alice, &bob, inviter.space(), &mut None, change).await;
        assert_eq!(state, "held");
        assert_eq!(page_put_away(&alice.device).await, (0, 0), "{state}");
    });
}

/// Alice deletes the project that holds the shared page: the page goes with it on her replica,
/// and the deletion reaches Bob through the page's space, so his vault drops it too and neither
/// replica holds an operation of the space.
#[test]
fn deleting_the_project_of_a_shared_page_ends_it_for_the_guest() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob) = shared_with(&network, &relay, editor()).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        assert_eq!(bob.device.count("notes_pages", SUB_PAGE).await, 1);

        let mut tx = alice
            .device
            .pool
            .begin()
            .await
            .expect("begin project delete");
        ganbaru_notes::writes::delete_project_pages_tx(&mut tx, NOTES_PROJECT)
            .await
            .expect("delete the project's pages");
        ganbaru_projects::project_commands::delete_project_tx(&mut tx, NOTES_PROJECT)
            .await
            .expect("delete the project");
        tx.commit().await.expect("commit project delete");
        assert_eq!(alice.device.count("notes_pages", ROOT_PAGE).await, 0);

        settle_until(alice, &bob, "the deletion reaching Bob", || async {
            bob.device.count("notes_pages", ROOT_PAGE).await == 0
        })
        .await;
        settle(alice, &bob).await;
        for (table, id) in [
            ("notes_pages", SUB_PAGE),
            ("notes_pages", SHARED_ROW),
            ("notes_databases", SHARED_DATABASE),
        ] {
            assert_eq!(
                alice.device.count(table, id).await,
                0,
                "Alice's {table} {id}"
            );
            assert_eq!(bob.device.count(table, id).await, 0, "Bob's {table} {id}");
        }
        assert_eq!(held_operations(&alice.device, space).await, 0);
        assert_eq!(held_operations(&bob.device, space).await, 0);
        // Her page outside the project stays.
        assert_eq!(alice.device.count("notes_pages", PRIVATE_PAGE).await, 1);
    });
}
