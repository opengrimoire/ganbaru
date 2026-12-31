//! Private channels and direct conversations of a shared project: Alice creates a channel, or a
//! direct conversation with no channel, held back from the project's space under keys that
//! commit to her, founds a child space for it with its own member list, and a project member she
//! does not list receives nothing of it, not the channel, its conversation, membership, or
//! message, until she admits him to the child.

use super::*;
use ganbaru_sync_contracts::{OrderKey, RowKey, creator_key, derived_key};

/// Carol, a project member no private conversation of these tests lists.
const CAROL: &str = "device-carol";
const CAROL_VAULT: &str = "vault-carol";
const CAROL_SEED: [u8; 32] = [23; 32];

/// The unique part of the private rows' keys.
const UNIQUE: &str = "private";

/// What the held root is: a private channel with its conversation, or a direct conversation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Held {
    Channel,
    Direct,
}

/// The keys of the private rows, minted by Alice.
pub(super) struct PrivateRows {
    held: Held,
    pub(super) channel: String,
    pub(super) conversation: String,
    pub(super) item: String,
    person: String,
}

impl PrivateRows {
    pub(super) fn of(alice: &Person, held: Held) -> Self {
        let person = alice.key().public_key().contact_id();
        let minted = |prefix: &str| {
            creator_key(prefix, &person, UNIQUE)
                .expect("creator key")
                .into_string()
        };
        Self {
            held,
            channel: minted("channel"),
            conversation: minted("conversation"),
            item: minted("conversation-item"),
            person,
        }
    }

    fn root(&self) -> ScopeRoot {
        let (kind, key) = match self.held {
            Held::Channel => (ScopeKind::ChatChannel, self.channel.as_str()),
            Held::Direct => (ScopeKind::ChatConversation, self.conversation.as_str()),
        };
        ScopeRoot {
            kind,
            key: RowKey::new(key).expect("row key"),
        }
    }

    /// The keys of the rows that must land in the held root's space and nowhere else.
    fn keys(&self) -> Vec<&str> {
        let mut keys = vec![self.conversation.as_str(), self.item.as_str()];
        if self.held == Held::Channel {
            keys.push(self.channel.as_str());
        }
        keys
    }
}

/// The channel row, which a direct conversation has none of.
const CHANNEL_ROW: &str = "INSERT INTO chat_channels
         (id, project_id, conversation_id, name, created_at, updated_at)
     SELECT ?4, 'shared', ?2, 'secret-plans', ?3, ?3
     WHERE ?1 IS NOT NULL AND ?5 IS NOT NULL AND ?6 IS NOT NULL AND ?7 IS NOT NULL
       AND ?8 IS NOT NULL";

/// Alice inserts the private rows (the channel when there is one, the conversation, her
/// membership, and a message) and holds the root back in the same transaction.
pub(super) async fn create_held(alice: &Person, rows: &PrivateRows) {
    create(alice, rows, true).await;
}

/// Alice inserts the same rows without holding the root back, so the whole project reads them.
async fn create_open(alice: &Person, rows: &PrivateRows) {
    create(alice, rows, false).await;
}

async fn create(alice: &Person, rows: &PrivateRows, hold: bool) {
    let membership = derived_key(
        "conversation-membership",
        &[&rows.conversation, &rows.person],
    )
    .expect("membership key");
    let order_key = OrderKey::rank(1).expect("order key").into_string();
    let kind = match rows.held {
        Held::Channel => "channel",
        Held::Direct => "direct_message",
    };
    let mut transaction = alice.device.pool.begin().await.expect("begin");
    let statements = [
        "INSERT INTO chat_participants
             (id, participant_kind, display_name, avatar_data, created_at, updated_at)
         SELECT ?1, 'local_user', 'Alice', '{\"kind\":\"initials\"}', ?3, ?3
         WHERE ?2 IS NOT NULL AND ?4 IS NOT NULL AND ?5 IS NOT NULL AND ?6 IS NOT NULL
           AND ?7 IS NOT NULL AND ?8 IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM chat_participants WHERE id = ?1)",
        "INSERT INTO chat_conversations
             (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         SELECT ?2, 'shared', ?8, ?3, ?3, ?3
         WHERE ?1 IS NOT NULL AND ?4 IS NOT NULL AND ?5 IS NOT NULL AND ?6 IS NOT NULL
           AND ?7 IS NOT NULL",
        CHANNEL_ROW,
        "INSERT INTO chat_conversation_memberships
             (conversation_id, participant_id, sync_key, membership_role, created_at, updated_at)
         SELECT ?2, ?1, ?5, 'owner', ?3, ?3
         WHERE ?4 IS NOT NULL AND ?6 IS NOT NULL AND ?7 IS NOT NULL AND ?8 IS NOT NULL",
        "INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         SELECT ?6, ?2, 'message', ?7, ?3
         WHERE ?1 IS NOT NULL AND ?4 IS NOT NULL AND ?5 IS NOT NULL AND ?8 IS NOT NULL",
        "INSERT INTO chat_communication_messages
             (item_id, author_participant_id, created_at, author_label_snapshot)
         SELECT ?6, ?1, ?3, 'Alice'
         WHERE ?2 IS NOT NULL AND ?4 IS NOT NULL AND ?5 IS NOT NULL AND ?7 IS NOT NULL
           AND ?8 IS NOT NULL",
    ];
    for (index, statement) in statements.into_iter().enumerate() {
        if statement == CHANNEL_ROW && rows.held == Held::Direct {
            continue;
        }
        sqlx::query(statement)
            .bind(&rows.person)
            .bind(&rows.conversation)
            .bind(TIMESTAMP)
            .bind(&rows.channel)
            .bind(membership.as_str())
            .bind(&rows.item)
            .bind(&order_key)
            .bind(kind)
            .execute(&mut *transaction)
            .await
            .unwrap_or_else(|error| panic!("insert private row {index}: {error}"));
    }
    if hold {
        Engine::vault()
            .hold_root(
                &mut transaction,
                &rows.root(),
                u64::try_from(now_ms()).expect("clock"),
            )
            .await
            .expect("hold the root");
    }
    transaction.commit().await.expect("commit");
}

/// Alice founds the child of her shared project rooted at the held root, with its own member
/// list, through the founding path the app takes.
pub(super) async fn found_private(inviter: &Inviter, rows: &PrivateRows) -> (SpaceId, Digest32) {
    let alice = &inviter.alice;
    let answer = alice
        .device
        .runtime
        .request_child_space(
            rows.root(),
            inviter.space(),
            SpaceMembership::Explicit,
            ChildSpaces::released(),
        )
        .expect("request a private space");
    alice.device.pass().await;
    let charter = answer
        .await
        .expect("founding answered")
        .expect("found the private space");
    (charter.charter.space, charter.hash())
}

/// Whether the merge state of `device` records any of `keys` as a row of `space`.
async fn rows_in(device: &Device, space: SpaceId, keys: &[&str]) -> bool {
    for key in keys {
        let found: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sync_rows WHERE space_id = ? AND row_key = ?")
                .bind(space.as_bytes().as_slice())
                .bind(*key)
                .fetch_one(&device.pool)
                .await
                .expect("read sync rows");
        if found > 0 {
            return true;
        }
    }
    false
}

/// Whether every key of `keys` is a row of `space` on `device`.
async fn all_in(device: &Device, space: SpaceId, keys: &[&str]) -> bool {
    for key in keys {
        if !rows_in(device, space, &[key]).await {
            return false;
        }
    }
    true
}

/// What a project member outside the child learns from the project's log: one bind of the
/// child, its scope kind, and a root key that commits to its creator alone, so the bind names
/// none of `hidden` (the member and the people the child lists), and no person of the child
/// reaches his device.
async fn assert_parent_log_hides_the_people(
    member: &Person,
    parent: SpaceId,
    child: SpaceId,
    rows: &PrivateRows,
    hidden: &[&Person],
) {
    let binds: Vec<(String, String)> = sqlx::query_as(
        "SELECT scope_kind, root_key FROM sync_binds WHERE space_id = ? AND child_space_id = ?",
    )
    .bind(parent.as_bytes().as_slice())
    .bind(child.as_bytes().as_slice())
    .fetch_all(&member.device.pool)
    .await
    .expect("read the parent's binds");
    let [(kind, root_key)] = binds.as_slice() else {
        panic!("the member's parent log holds one bind of the child: {binds:?}");
    };
    assert_eq!(kind, rows.root().kind.as_str());
    assert!(ganbaru_sync_contracts::key_commits_to(
        root_key,
        &rows.person
    ));
    for person in hidden {
        let id = person.key().public_key().contact_id();
        assert!(!root_key.contains(&id), "{root_key}");
    }
    let people: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_people WHERE space_id = ?")
        .bind(child.as_bytes().as_slice())
        .fetch_one(&member.device.pool)
        .await
        .expect("read the child's people");
    assert_eq!(people, 0, "the child's people never reach the member");
}

/// The private channel's name, which no device outside the child may learn.
const SECRET_NAME: &str = "secret-plans";

/// The tables and columns of `device`'s vault database whose stored value, read as text,
/// contains `needle`, across every table, index shadow, and sync state table.
async fn columns_holding(device: &Device, needle: &str) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
    )
    .fetch_all(&device.pool)
    .await
    .expect("list tables");
    let mut found = Vec::new();
    for table in tables {
        let columns: Vec<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info(?)")
            .bind(&table)
            .fetch_all(&device.pool)
            .await
            .expect("list columns");
        for column in columns {
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT COUNT(*) FROM \"{table}\" WHERE instr(CAST(\"{column}\" AS TEXT), ?) > 0"
            )))
            .bind(needle)
            .fetch_one(&device.pool)
            .await
            .unwrap_or_else(|error| panic!("scan {table}.{column}: {error}"));
            if count > 0 {
                found.push(format!("{table}.{column}"));
            }
        }
    }
    found
}

/// Whether `device` stores any operation of `space`.
async fn operations_of(device: &Device, space: SpaceId) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_ops WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .fetch_one(&device.pool)
        .await
        .expect("read operations")
}

/// Asserts that `member`, a project member the child does not list, holds no operation, row,
/// stored file, or name of the child.
async fn assert_learns_nothing_of(
    member: &Person,
    vault: &str,
    child: SpaceId,
    rows: &PrivateRows,
) {
    assert_eq!(operations_of(&member.device, child).await, 0);
    assert!(!rows_in(&member.device, child, &rows.keys()).await);
    let files = member.device.host.sync_files(vault).expect("sync files");
    assert!(
        !files
            .stored_spaces()
            .expect("stored spaces")
            .contains(&child),
        "the member keeps no files of the child"
    );
    assert_eq!(
        columns_holding(&member.device, SECRET_NAME).await,
        Vec::<String>::new(),
        "the private channel's name reaches no member outside it"
    );
}

/// A held root founded as a restricted child lands in its own space, never in the project's,
/// and a project member the child does not list receives none of its rows. Once Alice admits
/// him, his device enrolls through the project and the rows reach him.
async fn reaches_only_listed_members(held: Held) {
    let relay = start_relay().await;
    let network = Network::default();
    let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
    let mut carol = Person::new(&network, &relay, CAROL, CAROL_SEED, CAROL_VAULT).await;
    join(&inviter, &mut carol, &relay, Capabilities::COMMENT).await;
    let alice = &inviter.alice;
    let rows = PrivateRows::of(alice, held);
    create_held(alice, &rows).await;
    // Passes before the founding keep the held rows out of the project's space.
    for _ in 0..2 {
        alice.device.pass().await;
        bob.device.pass().await;
    }
    let keys = rows.keys();
    assert!(!rows_in(&alice.device, inviter.space(), &keys).await);

    let target = found_private(&inviter, &rows).await;
    let child = target.0;
    for _ in 0..SETTLE_ROUNDS {
        bob.device.pass().await;
        alice.device.pass().await;
    }
    {
        let mut conn = acquire(&alice.device.pool).await.expect("connection");
        let engine = Engine::vault();
        assert_eq!(
            engine
                .root_home(&mut conn, &rows.root())
                .await
                .expect("root home"),
            Some(child)
        );
        assert!(
            !engine
                .root_held(&mut conn, &rows.root())
                .await
                .expect("root held"),
            "the bind releases the hold"
        );
    }
    assert!(all_in(&alice.device, child, &keys).await);
    assert!(!rows_in(&alice.device, inviter.space(), &keys).await);
    assert!(!holds(&bob, child).await);
    assert!(!stores(&bob, child), "Bob keeps no files of the child");
    assert_parent_log_hides_the_people(&bob, inviter.space(), child, &rows, &[&bob, &carol]).await;
    assert!(!rows_in(&bob.device, inviter.space(), &keys).await);
    assert_eq!(bob.device.count("chat_channels", &rows.channel).await, 0);
    assert_eq!(
        bob.device
            .count("chat_conversations", &rows.conversation)
            .await,
        0
    );
    assert_eq!(
        bob.device
            .count("chat_conversation_items", &rows.item)
            .await,
        0
    );
    if held == Held::Channel {
        assert!(
            !columns_holding(&alice.device, SECRET_NAME).await.is_empty(),
            "the scan finds the name where it is stored"
        );
    }
    assert_learns_nothing_of(&bob, BOB_VAULT, child, &rows).await;

    // A pass that stores no new authorization record leaves Alice's collaboration lists alone,
    // and the pass that sequences her admission of Bob tells them, so his "not added" state
    // clears.
    let mut changes = alice.device.runtime.collaboration_changes();
    changes.mark_unchanged();
    alice.device.pass().await;
    assert!(
        !changes.has_changed().expect("change signal"),
        "a quiet pass changes nothing"
    );
    admit_bob(alice, &bob, target, Capabilities::COMMENT).await;
    assert!(
        changes.has_changed().expect("change signal"),
        "the admission sequenced"
    );
    let channels = i64::from(held == Held::Channel);
    settle_until(alice, &bob, "the private rows reaching Bob", || async {
        child_enrolls(alice, child, bob.id()).await
            && !joining(&bob, child).await
            && bob.device.count("chat_channels", &rows.channel).await == channels
            && bob
                .device
                .count("chat_conversations", &rows.conversation)
                .await
                == 1
            && bob
                .device
                .count("chat_conversation_items", &rows.item)
                .await
                == 1
    })
    .await;

    // Carol stays a project member the child never lists: once Bob is in, her log of the
    // project still names neither of them, and none of the private rows reach her.
    for _ in 0..SETTLE_ROUNDS {
        carol.device.pass().await;
        alice.device.pass().await;
    }
    assert!(!holds(&carol, child).await);
    assert_parent_log_hides_the_people(&carol, inviter.space(), child, &rows, &[&bob, &carol])
        .await;
    for key in keys {
        assert!(!rows_in(&carol.device, inviter.space(), &[key]).await);
    }
    assert_eq!(
        carol
            .device
            .count("chat_conversation_items", &rows.item)
            .await,
        0
    );
    assert_learns_nothing_of(&carol, CAROL_VAULT, child, &rows).await;
}

#[test]
fn a_private_channel_reaches_only_the_members_it_lists() {
    block_on(|| reaches_only_listed_members(Held::Channel));
}

#[test]
fn a_direct_conversation_reaches_only_the_members_it_lists() {
    block_on(|| reaches_only_listed_members(Held::Direct));
}

/// Once Alice narrows Bob in the project, the anchor's pass narrows his grant in a private
/// channel to what the project still grants, and he keeps the channel.
#[test]
fn a_project_narrowing_narrows_a_listed_member_of_a_private_channel() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, issued) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let parent = (
            inviter.space(),
            issued.invitation.invitation.charter_digest(),
        );
        let rows = PrivateRows::of(alice, Held::Channel);
        create_held(alice, &rows).await;
        let target = found_private(&inviter, &rows).await;
        let child = target.0;
        admit_bob(alice, &bob, target, Capabilities::COMMENT).await;
        settle_until(
            alice,
            &bob,
            "Bob enrolled in the private channel",
            || async { child_enrolls(alice, child, bob.id()).await && !joining(&bob, child).await },
        )
        .await;
        let bob_key = bob.key().public_key();
        assert_eq!(
            alice.access(child, &bob_key).await.capabilities,
            Capabilities::COMMENT
        );

        let entry = Entry::PersonAccess(ganbaru_sync_contracts::PersonAccess {
            person_key: bob_key,
            capabilities: Capabilities::NONE,
            expires_at_ms: None,
        });
        alice.sequence(alice_signs(alice, parent, entry)).await;
        settle_until(alice, &bob, "the channel narrowing Bob's grant", || async {
            alice.access(child, &bob_key).await.capabilities == Capabilities::NONE
        })
        .await;
        assert!(alice.access(child, &bob_key).await.member);
    });
}

/// A held channel that Alice releases to her project, with no other local change after the
/// release, seals into the project's space and reaches Bob: a seal that stalled on the held
/// captures runs again once the hold is gone.
#[test]
fn a_released_hold_seals_with_no_later_local_write() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let rows = PrivateRows::of(alice, Held::Channel);
        create_held(alice, &rows).await;
        for _ in 0..2 {
            alice.device.pass().await;
            bob.device.pass().await;
        }
        let keys = [rows.channel.as_str()];
        assert!(!rows_in(&alice.device, inviter.space(), &keys).await);

        let mut conn = acquire(&alice.device.pool).await.expect("connection");
        assert!(
            Engine::vault()
                .release_root(&mut conn, &rows.root())
                .await
                .expect("release the channel"),
            "the channel was held"
        );
        drop(conn);
        settle_until(alice, &bob, "the released channel reaching Bob", || async {
            rows_in(&alice.device, inviter.space(), &keys).await
                && bob.device.count("chat_channels", &rows.channel).await == 1
        })
        .await;
    });
}

/// The dialer of a device of a person: its personal link to the person's coordinator, and the
/// member listeners of the network.
struct OwnDialer {
    coordinator: Arc<dyn SyncDialer>,
    member: Arc<dyn SyncDialer>,
}

impl SyncDialer for OwnDialer {
    fn coordinator<'a>(
        &'a self,
        manager: &'a PairingManager,
        message: ControlMessage,
    ) -> DialFuture<'a> {
        self.coordinator.coordinator(manager, message)
    }

    fn member<'a>(
        &'a self,
        manager: &'a PairingManager,
        endpoints: &'a [String],
        fingerprint: &'a str,
        message: ControlMessage,
    ) -> DialFuture<'a> {
        self.member.member(manager, endpoints, fingerprint, message)
    }
}

/// A second computer of Alice enrolled with her desktop, which anchors the project, opening the
/// person key when `holds_person_key`, as a server would not.
pub(super) async fn link_tower(
    network: &Network,
    alice: &Person,
    holds_person_key: bool,
) -> Device {
    let dialer = Arc::new(OwnDialer {
        coordinator: Link::new().dialer(&alice.device),
        member: network.dialer(),
    });
    let tower = Device::of_person(
        "alice-tower",
        dialer,
        holds_person_key,
        ALICE_SEED,
        ALICE_VAULT,
    )
    .await;
    network.attach(&tower);
    link_to(&alice.device, &tower, "Tower").await;
    tower
}

/// Whether `device` holds a writer of its own in `space`, which it needs to seal there.
pub(super) async fn writes_in(device: &Device, space: SpaceId) -> bool {
    device
        .state
        .lock()
        .await
        .spaces
        .states
        .get(&space)
        .is_some_and(|state| state.writer.is_some())
}

/// A private channel reaches every device of its founder through the personal enrollment
/// rows, whether the founding enrolled the device or it was enrolled after, and with or without
/// the person key on it: the device reads the channel's rows and writes back to Alice's
/// desktop. Bob, a project member the channel does not list, learns nothing of it.
async fn reaches_every_device_of_its_founder(enrolled_before: bool, holds_person_key: bool) {
    let relay = start_relay().await;
    let network = Network::default();
    let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
    let alice = &inviter.alice;
    let rows = PrivateRows::of(alice, Held::Channel);
    create_held(alice, &rows).await;
    let early = if enrolled_before {
        let tower = link_tower(&network, alice, holds_person_key).await;
        let mut joined = false;
        for _ in 0..3 * SETTLE_ROUNDS {
            alice.device.pass().await;
            tower.pass().await;
            if writes_in(&tower, inviter.space()).await {
                joined = true;
                break;
            }
        }
        assert!(joined, "the tower joins the project before the founding");
        Some(tower)
    } else {
        None
    };
    let (child, _) = found_private(&inviter, &rows).await;
    let tower = match early {
        Some(tower) => tower,
        None => link_tower(&network, alice, holds_person_key).await,
    };
    let mut reached = false;
    for _ in 0..4 * SETTLE_ROUNDS {
        alice.device.pass().await;
        tower.pass().await;
        bob.device.pass().await;
        if writes_in(&tower, child).await
            && tower.count("chat_channels", &rows.channel).await == 1
            && tower.count("chat_conversation_items", &rows.item).await == 1
        {
            reached = true;
            break;
        }
    }
    assert!(
        reached,
        "the private channel reaches the tower: writer {}, channel {}, item {}, spaces {:?}",
        writes_in(&tower, child).await,
        tower.count("chat_channels", &rows.channel).await,
        tower.count("chat_conversation_items", &rows.item).await,
        tower.runtime.space_statuses(),
    );
    assert!(all_in(&tower, child, &rows.keys()).await);
    assert!(!rows_in(&tower, inviter.space(), &rows.keys()).await);

    let posted = "2027-01-02T00:00:00.000Z";
    sqlx::query("UPDATE chat_channels SET topic = 'from the tower', updated_at = ? WHERE id = ?")
        .bind(posted)
        .bind(&rows.channel)
        .execute(&tower.pool)
        .await
        .expect("edit the channel on the tower");
    let mut written = false;
    for _ in 0..SETTLE_ROUNDS {
        tower.pass().await;
        alice.device.pass().await;
        let topic: String = sqlx::query_scalar("SELECT topic FROM chat_channels WHERE id = ?")
            .bind(&rows.channel)
            .fetch_one(&alice.device.pool)
            .await
            .expect("read the channel");
        if topic == "from the tower" {
            written = true;
            break;
        }
    }
    assert!(written, "the tower's edit reaches Alice's desktop");

    for _ in 0..2 {
        bob.device.pass().await;
        alice.device.pass().await;
    }
    assert!(!holds(&bob, child).await);
    assert_learns_nothing_of(&bob, BOB_VAULT, child, &rows).await;
}

#[test]
fn a_private_channel_reaches_a_computer_its_founding_enrolled() {
    block_on(|| reaches_every_device_of_its_founder(true, true));
}

#[test]
fn a_private_channel_reaches_a_device_enrolled_later_without_the_person_key() {
    block_on(|| reaches_every_device_of_its_founder(false, false));
}

mod converted;
mod joined_siblings;
mod member_founded;
mod opened;
