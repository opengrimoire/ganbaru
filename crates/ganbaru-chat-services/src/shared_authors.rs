//! Display identity of Chat messages that live in a shared space.
//!
//! A message row's author label snapshot, and the participant row it points at, are writer
//! claims: any member who may post can seal another person's name or id there. In a shared space
//! readers therefore name the author the signed log binds, the person whose device created the
//! message or that person's published agent, and take the name, hue, and standing from what this
//! device knows about that participant.

use std::collections::HashMap;

use ganbaru_chat_contracts::models::{
    ChatConversationPersonRead, ChatError, ChatErrorCode, ChatReactionPersonRead, ChatResult,
    ChatSharedAuthorKind, ChatSharedAuthorRead, ChatSharedAuthorStanding,
};
use ganbaru_collaboration::{
    COLOR_HUES, MemberStatus, PeopleSources, PersonEntry, key_hue, members_of_space,
    members_of_space_on, shows_name,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::Engine;
use ganbaru_sync::manifest::vault::chat::MESSAGES_TABLE;
use ganbaru_sync::scope::{Home, Resolver, shared_ancestors};
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_contracts::chat_agents::{is_person_participant_key, published_agent_owner};
use sqlx::{Row, SqliteConnection, SqlitePool};

use crate::space_guard::{ConversationHome, conversation_home_on};

/// The name a published agent shows, when it shows one, and its hue.
type PublishedAgentLook = (Option<String>, u16);

/// What a page read learned about the people of the spaces its messages live in, so each space's
/// members, directory, and contacts are read once per page rather than once per message.
#[derive(Default)]
pub(crate) struct SharedAuthors {
    /// The local person's key, once read. The inner `None` is a vault without an identity.
    own: Option<Option<PersonPublicKey>>,
    /// The own key, contacts, and the directory rows of every space read so far.
    people: Option<PeopleSources>,
    /// The listed people of each space read so far, with their standing.
    spaces: HashMap<SpaceId, Vec<(PersonPublicKey, MemberStatus)>>,
    /// The shared spaces each space read so far descends from, for those that needed them.
    ancestors: HashMap<SpaceId, Vec<SpaceId>>,
    /// The full names listed people share in each space read so far, for those who share one.
    full_names: HashMap<(SpaceId, PersonPublicKey), String>,
    /// The published agents read so far, keyed by space and agent id.
    agents: HashMap<(SpaceId, String), Option<PublishedAgentLook>>,
    /// The homes of the records read so far.
    homes: Resolver,
    /// The local participant id, once read.
    own_participant_id: Option<String>,
    /// The sync engine the reads resolve homes and authors with, built once per page because
    /// building it checks the whole vault manifest.
    engine: Option<Engine>,
}

/// The verified author of message `item_id`, or `None` when the message lives in the personal
/// space or has no merge state, where the snapshot is this person's own label. A message whose
/// space is still being bound or cannot be found gets an author with nothing known, so a reader
/// never falls back to the snapshot outside the personal space.
pub(crate) async fn shared_message_author(
    pool: &SqlitePool,
    item_id: &str,
    authors: &mut SharedAuthors,
) -> ChatResult<Option<ChatSharedAuthorRead>> {
    let engine = authors.engine.get_or_insert_with(Engine::vault);
    let mut conn = pool.acquire().await.map_err(read_error)?;
    let home = authors
        .homes
        .resolve(engine, &mut conn, MESSAGES_TABLE, item_id)
        .await
        .map_err(read_error)?;
    let space = match home {
        Home::Personal | Home::Unresolved(ganbaru_sync::scope::Unresolved::Missing) => {
            return Ok(None);
        }
        Home::Space(space) => space,
        Home::Pending(_) | Home::Unresolved(_) => return Ok(Some(unknown_author(None))),
    };
    let participant_id = engine
        .verified_author(&mut conn, space, MESSAGES_TABLE, item_id)
        .await
        .map_err(read_error)?;
    drop(conn);
    match participant_id {
        Some(participant_id) => authors
            .describe(pool, space, participant_id)
            .await
            .map(Some),
        None => Ok(Some(unknown_author(None))),
    }
}

/// The people `person_ids` who reacted to message `item_id`, in the given order. In a shared
/// space each is named as this device knows them there; elsewhere only the local person reacts,
/// and a name is left to the reader, which shows the local person's own.
pub(crate) async fn reaction_people(
    pool: &SqlitePool,
    item_id: &str,
    person_ids: Vec<String>,
    authors: &mut SharedAuthors,
) -> ChatResult<Vec<ChatReactionPersonRead>> {
    if person_ids.is_empty() {
        return Ok(Vec::new());
    }
    let engine = authors.engine.get_or_insert_with(Engine::vault);
    let home = {
        let mut conn = pool.acquire().await.map_err(read_error)?;
        authors
            .homes
            .resolve(engine, &mut conn, MESSAGES_TABLE, item_id)
            .await
            .map_err(read_error)?
    };
    let own_id = authors.own_participant_id(pool).await?.to_owned();
    let mut people = Vec::with_capacity(person_ids.len());
    for participant_id in person_ids {
        let is_self = own_id == participant_id;
        let display_name = match home {
            Home::Space(space) if !is_self => {
                authors.person(pool, space, &participant_id).await?.name
            }
            _ => None,
        };
        people.push(ChatReactionPersonRead {
            participant_id,
            display_name,
            is_self,
        });
    }
    Ok(people)
}

/// Where conversation `conversation_id` lives and the participant ids of the people who can read
/// it, the local person first, read on `conn` so a caller inside a transaction reads its own
/// snapshot: the active members of a shared conversation's space, or the local person alone in
/// the personal space.
async fn conversation_readers_on(
    conn: &mut SqliteConnection,
    conversation_id: &str,
) -> ChatResult<(ConversationHome, Vec<String>)> {
    let own_id = ganbaru_chat::local_participant::local_participant_id(&mut *conn).await?;
    let home = conversation_home_on(conn, conversation_id).await?;
    let mut readers = vec![own_id];
    if let ConversationHome::Shared(space) = home {
        let members = members_of_space_on(conn, &space, now_ms())
            .await
            .map_err(read_error)?;
        for member in members {
            let person_id = member.person.contact_id();
            if member.status == MemberStatus::Active && !readers.contains(&person_id) {
                readers.push(person_id);
            }
        }
    }
    Ok((home, readers))
}

/// Refuses a mention of person `person_id` in conversation `conversation_id` unless the person
/// can read it, so a mention never reaches someone the conversation is hidden from.
pub(crate) async fn require_conversation_reader_on(
    conn: &mut SqliteConnection,
    conversation_id: &str,
    person_id: &str,
) -> ChatResult<()> {
    let (_, readers) = conversation_readers_on(conn, conversation_id).await?;
    if readers.iter().any(|reader| reader == person_id) {
        return Ok(());
    }
    Err(ChatError::validation(
        "references",
        "The mentioned person cannot read this conversation",
    ))
}

/// The people who can read conversation `conversation_id`, the local person first, each named as
/// this device knows them in the conversation's space.
pub(crate) async fn conversation_people(
    pool: &SqlitePool,
    conversation_id: &str,
) -> ChatResult<Vec<ChatConversationPersonRead>> {
    let (home, readers) = {
        let mut conn = pool.acquire().await.map_err(read_error)?;
        conversation_readers_on(&mut conn, conversation_id).await?
    };
    let mut authors = SharedAuthors::default();
    let mut people = Vec::with_capacity(readers.len());
    for (index, participant_id) in readers.into_iter().enumerate() {
        let is_self = index == 0;
        let known = match home {
            ConversationHome::Shared(space) if !is_self => {
                Some(authors.person(pool, space, &participant_id).await?)
            }
            _ => None,
        };
        let (display_name, published_name, full_name, person_key, hue) =
            known.map_or((None, None, None, None, None), |person| {
                (
                    person.name,
                    person.published_name,
                    person.full_name,
                    person.person_key,
                    person.hue,
                )
            });
        people.push(ChatConversationPersonRead {
            participant_id,
            display_name,
            published_name,
            full_name,
            person_key,
            hue,
            is_self,
        });
    }
    Ok(people)
}

/// An author this device knows nothing about beyond, at most, its participant id.
fn unknown_author(participant_id: Option<String>) -> ChatSharedAuthorRead {
    ChatSharedAuthorRead {
        participant_id,
        display_name: None,
        published_name: None,
        full_name: None,
        kind: ChatSharedAuthorKind::Unknown,
        person_key: None,
        hue: None,
        owner_name: None,
        is_self: false,
        standing: ChatSharedAuthorStanding::Unknown,
    }
}

/// How a person listed in a space, or missing from it, stands as an author.
fn standing_of(status: Option<MemberStatus>) -> ChatSharedAuthorStanding {
    match status {
        Some(MemberStatus::Active | MemberStatus::Pending) => ChatSharedAuthorStanding::Member,
        Some(MemberStatus::Expired | MemberStatus::Removed) | None => {
            ChatSharedAuthorStanding::Left
        }
    }
}

impl SharedAuthors {
    /// The participant id of the person using this device, read once.
    pub(crate) async fn own_participant_id(&mut self, pool: &SqlitePool) -> ChatResult<&str> {
        let own_id = match self.own_participant_id.take() {
            Some(own_id) => own_id,
            None => ganbaru_chat::local_participant::local_participant_id(pool).await?,
        };
        Ok(self.own_participant_id.insert(own_id))
    }

    /// Describes the verified author `participant_id` of a message in `space`.
    async fn describe(
        &mut self,
        pool: &SqlitePool,
        space: SpaceId,
        participant_id: String,
    ) -> ChatResult<ChatSharedAuthorRead> {
        if let Some(owner_id) = published_agent_owner(&participant_id) {
            let agent = self.agent(pool, space, &participant_id).await?;
            let owner = self.person(pool, space, &owner_id).await?;
            return Ok(ChatSharedAuthorRead {
                display_name: agent.as_ref().and_then(|(name, _)| name.clone()),
                published_name: None,
                full_name: None,
                kind: ChatSharedAuthorKind::PublishedAgent,
                hue: agent
                    .map(|(_, hue)| hue)
                    .or(owner.hue)
                    .filter(|hue| *hue < COLOR_HUES),
                person_key: owner.person_key,
                owner_name: owner.name,
                is_self: owner.is_self,
                standing: owner.standing,
                participant_id: Some(participant_id),
            });
        }
        if !is_person_participant_key(&participant_id) {
            return Ok(unknown_author(Some(participant_id)));
        }
        let person = self.person(pool, space, &participant_id).await?;
        Ok(ChatSharedAuthorRead {
            display_name: person.name,
            published_name: person.published_name,
            full_name: person.full_name,
            kind: ChatSharedAuthorKind::Person,
            person_key: person.person_key,
            hue: person.hue,
            owner_name: None,
            is_self: person.is_self,
            standing: person.standing,
            participant_id: Some(participant_id),
        })
    }

    /// What this device knows about the person `person_id` while viewing `space`. A person the
    /// space does not list, such as one left out of a channel made private after they wrote in it,
    /// keeps the name that a space above it lists them with, and stands as someone who left.
    async fn person(
        &mut self,
        pool: &SqlitePool,
        space: SpaceId,
        person_id: &str,
    ) -> ChatResult<KnownPerson> {
        self.load_space(pool, space).await?;
        let listed = self.listed(space, person_id);
        let mut known_above = None;
        if listed.is_none() {
            for ancestor in self.ancestors(pool, space).await? {
                self.load_space(pool, ancestor).await?;
                known_above = self.listed(ancestor, person_id).map(|(key, _)| key);
                if known_above.is_some() {
                    break;
                }
            }
        }
        let own = self.own.flatten();
        let people = self.people.as_ref();
        let key = listed.map(|(key, _)| key).or(known_above).or_else(|| {
            let own = own.filter(|key| key.contact_id() == person_id);
            let contact = || {
                people?
                    .contacts
                    .keys()
                    .find(|key| key.contact_id() == person_id)
                    .copied()
            };
            own.or_else(contact)
        });
        let Some(key) = key else {
            return Ok(KnownPerson {
                person_key: None,
                name: None,
                published_name: None,
                full_name: None,
                hue: None,
                is_self: false,
                standing: ChatSharedAuthorStanding::Left,
            });
        };
        let view = people.map(|people| people.resolve_in(Some(space), &key));
        let is_self = own == Some(key);
        let published_name = people
            .and_then(|people| people.members.get(&(space, key)))
            .map(|entry| entry.name.clone())
            .filter(|name| !is_self && shows_name(name));
        let full_name = self
            .full_names
            .get(&(space, key))
            .filter(|_| !is_self)
            .cloned();
        Ok(KnownPerson {
            person_key: Some(key.to_text()),
            name: view.as_ref().and_then(|view| view.name.clone()),
            published_name,
            full_name,
            hue: Some(view.map_or_else(|| key_hue(&key), |view| view.hue)),
            is_self,
            standing: standing_of(listed.map(|(_, status)| status)),
        })
    }

    /// The person `person_id` as `space`, already read, lists them.
    fn listed(&self, space: SpaceId, person_id: &str) -> Option<(PersonPublicKey, MemberStatus)> {
        self.spaces
            .get(&space)?
            .iter()
            .find(|(key, _)| key.contact_id() == person_id)
            .copied()
    }

    /// The shared spaces `space` descends from, nearest first, read once. Everyone who reads
    /// `space` reads their directories too.
    async fn ancestors(&mut self, pool: &SqlitePool, space: SpaceId) -> ChatResult<Vec<SpaceId>> {
        if let Some(ancestors) = self.ancestors.get(&space) {
            return Ok(ancestors.clone());
        }
        let mut conn = pool.acquire().await.map_err(read_error)?;
        let ancestors = shared_ancestors(&mut conn, space)
            .await
            .map_err(read_error)?;
        self.ancestors.insert(space, ancestors.clone());
        Ok(ancestors)
    }

    /// Reads the local person's key once.
    async fn load_own(&mut self, pool: &SqlitePool) -> ChatResult<()> {
        if self.own.is_none() {
            let identity = ganbaru_people::identity::load_identity_row(pool)
                .await
                .map_err(read_error)?;
            self.own = Some(
                identity.and_then(|identity| PersonPublicKey::from_text(&identity.public_key).ok()),
            );
        }
        Ok(())
    }

    /// Reads the own key and contacts once, and the people and directory of `space` once.
    async fn load_space(&mut self, pool: &SqlitePool, space: SpaceId) -> ChatResult<()> {
        self.load_own(pool).await?;
        if self.people.is_none() {
            let mut people = PeopleSources::default();
            for contact in ganbaru_people::store::list_contacts(pool)
                .await
                .map_err(read_error)?
            {
                if let Ok(key) = PersonPublicKey::from_text(&contact.public_key) {
                    let entry = PersonEntry {
                        name: contact.display_name,
                        hue: None,
                    };
                    people.contacts.insert(key, entry);
                }
            }
            self.people = Some(people);
        }
        if self.spaces.contains_key(&space) {
            return Ok(());
        }
        let members = members_of_space(pool, &space, now_ms())
            .await
            .map_err(read_error)?;
        let rows = sqlx::query(
            "SELECT person_id, name, hue, full_name FROM collaboration_space_members WHERE space_id = ?",
        )
        .bind(space.to_hex())
        .fetch_all(pool)
        .await
        .map_err(read_error)?;
        let mut directory: HashMap<String, (PersonEntry, String)> =
            HashMap::with_capacity(rows.len());
        for row in rows {
            let person_id: String = row.try_get("person_id").map_err(read_error)?;
            let name: String = row.try_get("name").map_err(read_error)?;
            let full_name: String = row.try_get("full_name").map_err(read_error)?;
            let hue = row
                .try_get::<i64, _>("hue")
                .ok()
                .and_then(|hue| u16::try_from(hue).ok());
            directory.insert(person_id, (PersonEntry { name, hue }, full_name));
        }
        let people = self.people.get_or_insert_with(PeopleSources::default);
        let mut listed = Vec::with_capacity(members.len());
        for member in members {
            if let Some((entry, full_name)) = directory.get(&member.person.contact_id()) {
                people.members.insert((space, member.person), entry.clone());
                if shows_name(full_name) {
                    self.full_names
                        .insert((space, member.person), full_name.clone());
                }
            }
            listed.push((member.person, member.status));
        }
        self.spaces.insert(space, listed);
        Ok(())
    }

    /// The name and hue `agent_id` is published under in `space`, or else in the nearest space
    /// above it that lists the agent.
    async fn agent(
        &mut self,
        pool: &SqlitePool,
        space: SpaceId,
        agent_id: &str,
    ) -> ChatResult<Option<PublishedAgentLook>> {
        if let Some(agent) = self.agent_in(pool, space, agent_id).await? {
            return Ok(Some(agent));
        }
        for ancestor in self.ancestors(pool, space).await? {
            if let Some(agent) = self.agent_in(pool, ancestor, agent_id).await? {
                return Ok(Some(agent));
            }
        }
        Ok(None)
    }

    /// The name and hue `agent_id` is published under in `space` itself, among the agents its
    /// owner publishes within the cap.
    async fn agent_in(
        &mut self,
        pool: &SqlitePool,
        space: SpaceId,
        agent_id: &str,
    ) -> ChatResult<Option<PublishedAgentLook>> {
        let cache_key = (space, agent_id.to_string());
        if let Some(agent) = self.agents.get(&cache_key) {
            return Ok(agent.clone());
        }
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT name, hue FROM collaboration_space_agents agent
             WHERE agent.space_id = ? AND agent.agent_id = ? AND {}",
            ganbaru_sync_contracts::chat_agents::published_agent_within_cap_sql("agent")
        )))
        .bind(space.to_hex())
        .bind(agent_id)
        .fetch_optional(pool)
        .await
        .map_err(read_error)?;
        let agent = match row {
            Some(row) => {
                let name: String = row.try_get("name").map_err(read_error)?;
                let hue = u16::try_from(row.try_get::<i64, _>("hue").map_err(read_error)?).ok();
                hue.map(|hue| (shows_name(&name).then_some(name), hue))
            }
            None => None,
        };
        self.agents.insert(cache_key, agent.clone());
        Ok(agent)
    }
}

/// What this device knows about one person while viewing a space.
struct KnownPerson {
    person_key: Option<String>,
    name: Option<String>,
    /// The name the person publishes in the space, when it shows one.
    published_name: Option<String>,
    /// The full name the person shares in the space, when they share one.
    full_name: Option<String>,
    hue: Option<u16>,
    is_self: bool,
    standing: ChatSharedAuthorStanding,
}

/// The current time in milliseconds since the Unix epoch, the clock member access ends on.
fn now_ms() -> i64 {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
}

/// A failure to read the people of a shared conversation, which fails the read.
fn read_error<E: std::fmt::Display>(error: E) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        format!("Read the people of a shared conversation: {error}"),
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_contacts::PersonKeyPair;
    use ganbaru_sync_contracts::chat_agents::published_agent_key;

    #[test]
    fn standing_counts_only_live_access_as_member() {
        assert_eq!(
            standing_of(Some(MemberStatus::Active)),
            ChatSharedAuthorStanding::Member
        );
        assert_eq!(
            standing_of(Some(MemberStatus::Pending)),
            ChatSharedAuthorStanding::Member
        );
        assert_eq!(
            standing_of(Some(MemberStatus::Removed)),
            ChatSharedAuthorStanding::Left
        );
        assert_eq!(
            standing_of(Some(MemberStatus::Expired)),
            ChatSharedAuthorStanding::Left
        );
        assert_eq!(standing_of(None), ChatSharedAuthorStanding::Left);
    }

    /// Someone left out of a channel made private keeps, on what they and their agents wrote
    /// there, the names the project lists them with, and never counts as in the channel.
    #[tokio::test]
    async fn an_author_the_space_does_not_list_keeps_the_name_a_space_above_it_lists() {
        let pool = ganbaru_db::test_support::migrated_memory_pool().await;
        let project = SpaceId::from_bytes([1; 16]);
        let channel = SpaceId::from_bytes([2; 16]);
        let left_out = PersonKeyPair::from_seed(&[7; 32]).unwrap().public_key();
        let person_id = left_out.contact_id();
        let agent_id = published_agent_key(&person_id, "agent-reviewer").unwrap();
        let personal = SpaceId::from_bytes([9; 16]);
        for (space, parent) in [(project, personal), (channel, project)] {
            sqlx::query(
                "INSERT INTO sync_spaces
                    (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
                     anchor_device_id, local_device_id)
                 VALUES (?, ?, 'shared', ?, 'explicit', 0, 'anchor.desktop', 'anchor.desktop')",
            )
            .bind(space.as_bytes().as_slice())
            .bind(space.to_hex())
            .bind(parent.as_bytes().as_slice())
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO sync_people
                (space_id, person_key, is_owner, direct_capabilities, admitted_revision)
             VALUES (?, ?, 0, 1, 0)",
        )
        .bind(project.as_bytes().as_slice())
        .bind(left_out.as_bytes().as_slice())
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO collaboration_space_members (space_id, person_id, name, hue, sync_key)
             VALUES (?, ?, 'Carol', 120, 'member:carol')",
        )
        .bind(project.to_hex())
        .bind(&person_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO collaboration_space_agents
                (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
             VALUES (?, ?, ?, 'Reviewer', 200, 'Codex', 'agent:reviewer')",
        )
        .bind(project.to_hex())
        .bind(&person_id)
        .bind(&agent_id)
        .execute(&pool)
        .await
        .unwrap();

        let mut authors = SharedAuthors::default();
        authors.ancestors.insert(channel, vec![project]);
        let person = authors
            .describe(&pool, channel, person_id.clone())
            .await
            .unwrap();
        assert_eq!(person.display_name.as_deref(), Some("Carol"));
        assert_eq!(person.standing, ChatSharedAuthorStanding::Left);
        let agent = authors.describe(&pool, channel, agent_id).await.unwrap();
        assert_eq!(agent.display_name.as_deref(), Some("Reviewer"));
        assert_eq!(agent.owner_name.as_deref(), Some("Carol"));
        assert_eq!(agent.standing, ChatSharedAuthorStanding::Left);

        let mut apart = SharedAuthors::default();
        apart.ancestors.insert(channel, Vec::new());
        let unnamed = apart.describe(&pool, channel, person_id).await.unwrap();
        assert_eq!(unnamed.display_name, None);
    }

    #[tokio::test]
    async fn a_page_builds_its_sync_engine_once() {
        let pool = crate::tests::repository::pool_with_thread().await;
        let mut authors = SharedAuthors::default();
        let mut engines = Vec::new();
        for item_id in ["item:first", "item:second"] {
            shared_message_author(&pool, item_id, &mut authors)
                .await
                .unwrap();
            reaction_people(&pool, item_id, vec!["participant:a".into()], &mut authors)
                .await
                .unwrap();
            engines.push(std::ptr::from_ref(authors.engine.as_ref().unwrap()));
        }
        assert_eq!(engines[0], engines[1]);
    }
}
