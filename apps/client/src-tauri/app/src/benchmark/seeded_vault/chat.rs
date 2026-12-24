//! Chat: the default channel of every project, organizational messages across the ordinary
//! projects' channels, the large channel, and agent threads with their provider events.
//!
//! Organizational messages go in through bulk SQL that mirrors the post path: item, message,
//! revision, references, then the current revision, whose update fills the search index. This
//! builder writes every message as the local person; [`super::chat_readers`] then gives some
//! replies to an agent. Reactions come from the local person, and a mention names that person and
//! roots a reply thread, as a posted mention does. Agent threads go through the production event
//! repository, which projects each event into the timeline.

use super::notes::share;
use super::rng::{SplitMix64, rank_key, stamp};
use super::{Progress, Seed, names};
use chrono::{DateTime, Duration, Utc};
use ganbaru_chat::events::{
    CanonicalEvent, CanonicalRuntimeEvent, ContentDeltaEvent, ItemLifecycleEvent,
    ProposedPlanCompletedEvent, ProposedPlanDeltaEvent, TurnCompletedEvent, TurnStartedEvent,
};
use ganbaru_chat::ids::{
    CONVERSATION_ITEM_ID_PREFIX, MESSAGE_REFERENCE_ID_PREFIX, MESSAGE_REVISION_ID_PREFIX,
    REPLY_THREAD_ID_PREFIX, creator_id, derived_id,
};
use ganbaru_chat::models::{
    ActivityStatus, CanonicalItemKind, ChatEventId, ChatThreadId, ChatTurnId, ChatTurnState,
    ContentStreamKind, InteractionMode, ProviderFamilyId, ProviderInstanceId, SafetyMode,
    TurnModeSnapshot, UtcTimestamp,
};
use ganbaru_chat::repository::events::{AppendCanonicalEventRequest, append_canonical_event};
use sqlx::{Row, Sqlite, Transaction};
use std::collections::BTreeMap;

/// Percent of root messages that mention the local person and so root a reply thread.
const MENTION_PERCENT: u64 = 12;
/// Percent of messages that answer a recent reply thread instead of starting a root message.
const REPLY_PERCENT: u64 = 30;
/// Percent of messages that carry reactions.
const REACTION_PERCENT: u64 = 15;
/// Recent reply threads a reply picks from.
const OPEN_THREADS: usize = 3;
/// Reactions the seeded person uses: `emoji:` followed by the emoji.
const REACTIONS: [&str; 5] = [
    "emoji:\u{1F44D}",
    "emoji:\u{2705}",
    "emoji:\u{1F440}",
    "emoji:\u{1F389}",
    "emoji:\u{2764}\u{FE0F}",
];
/// The local person's display name, as the participant row the Chat defaults create holds it.
const LOCAL_LABEL: &str = "You";
/// Rich content the composer sends with a plain text message.
const RICH_CONTENT: &str = r#"{"type":"document","children":[]}"#;

/// Agent thread layout: rows per turn, of which the first [`MESSAGES_PER_TURN`] even slots are
/// assistant messages, the last is a proposed plan, and the rest are tool activities.
pub(super) const ROWS_PER_TURN: u32 = 10;
pub(super) const MESSAGES_PER_TURN: u32 = 4;
/// Tool activities per turn: every row that is neither a message nor the plan.
pub(super) const ACTIVITIES_PER_TURN: u32 = ROWS_PER_TURN - MESSAGES_PER_TURN - 1;
/// Events every turn writes besides content deltas: start, one per row, the plan completion,
/// and the end.
pub(super) const FIXED_EVENTS_PER_TURN: u32 = ROWS_PER_TURN + 3;
const PROVIDER_FAMILY_ID: &str = "codex";
const PROVIDER_INSTANCE_ID: &str = "seeded";
/// Seconds between two events of one thread.
const EVENT_SECONDS: i64 = 2;
/// Tool activity kinds the threads cycle through, with the title each one shows.
const ACTIVITY_KINDS: [(CanonicalItemKind, &str); 5] = [
    (CanonicalItemKind::CommandExecution, "pnpm test"),
    (CanonicalItemKind::FileChange, "Edit src/lib/model.ts"),
    (CanonicalItemKind::DynamicToolCall, "Read"),
    (CanonicalItemKind::WebSearch, "Search the documentation"),
    (CanonicalItemKind::McpToolCall, "List project tasks"),
];

/// Seeds every Chat row of the profile.
pub(super) async fn seed(seed: &Seed<'_>) -> Result<(), String> {
    let projects = ensure_defaults(seed).await?;
    let person_id = ganbaru_chat::local_participant::local_participant_id(seed.pool)
        .await
        .map_err(|error| format!("read the local Chat participant: {}", error.message))?;
    let mut rng = seed.rng("chat");
    let ordinary: Vec<&ProjectChat> = projects
        .iter()
        .filter(|project| project.id.starts_with(names::PROJECT_ID_PREFIX) && !project.is_add_on())
        .collect();
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    let total = seed.counts.chat_messages as usize;
    let large_messages = seed.add_ons.large_channel_messages as usize;
    let mut progress = Progress::new(
        seed.options,
        "chat message",
        (total + large_messages) as u64,
    );
    for (index, project) in ordinary.iter().enumerate() {
        let channel = ChannelPlan {
            conversation_id: project.conversation_id.clone(),
            start: project.created,
            end: seed.anchor(),
            messages: share(total, ordinary.len(), index),
        };
        seed_messages(&mut tx, &mut rng, &person_id, &channel, &mut progress).await?;
    }
    let large = projects
        .iter()
        .find(|project| project.id == names::LARGE_PROJECT_ID)
        .ok_or("the large project has no Chat defaults")?;
    let conversation_id = insert_large_channel(&mut tx, &person_id, large).await?;
    let channel = ChannelPlan {
        conversation_id,
        start: large.created,
        end: seed.anchor(),
        messages: large_messages,
    };
    seed_messages(&mut tx, &mut rng, &person_id, &channel, &mut progress).await?;
    settle_activity(&mut tx).await?;
    tx.commit().await.map_err(|e| e.to_string())?;
    seed_agent_threads(seed, &ordinary).await
}

/// A project as Chat sees it after its defaults exist.
struct ProjectChat {
    id: String,
    conversation_id: String,
    working_folder_id: String,
    created: DateTime<Utc>,
}

impl ProjectChat {
    fn is_add_on(&self) -> bool {
        self.id == names::LARGE_PROJECT_ID || self.id == names::COMPLETED_PROJECT_ID
    }
}

/// Creates the default channel of every project at the project's creation time, as opening
/// Chat in it does, and restamps the rows that take the wall clock.
async fn ensure_defaults(seed: &Seed<'_>) -> Result<Vec<ProjectChat>, String> {
    let rows = sqlx::query(
        "SELECT project.id, project.created_at,
                (SELECT folder.id FROM project_working_folders folder
                 WHERE folder.project_id = project.id ORDER BY folder.sort_order, folder.id
                 LIMIT 1) AS folder_id
         FROM projects project ORDER BY project.created_at, project.id",
    )
    .fetch_all(seed.pool)
    .await
    .map_err(|e| format!("read seeded projects: {e}"))?;
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    let mut projects = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.get("id");
        let created_at: String = row.get("created_at");
        let created = DateTime::parse_from_rfc3339(&created_at)
            .map_err(|e| format!("seeded project time {created_at}: {e}"))?
            .with_timezone(&Utc);
        let now = timestamp(created)?;
        ganbaru_chat::project_defaults::ensure_project_chat_defaults(&mut tx, &id, &now)
            .await
            .map_err(|error| format!("seed Chat defaults of {id}: {}", error.message))?;
        let (conversation_id, _) = ganbaru_chat::project_defaults::default_channel_ids(&id)
            .map_err(|error| error.message)?;
        let working_folder_id: Option<String> = row.get("folder_id");
        projects.push(ProjectChat {
            working_folder_id: working_folder_id
                .ok_or_else(|| format!("seeded project {id} has no working folder"))?,
            id,
            conversation_id,
            created,
        });
    }
    let first = projects
        .first()
        .map_or_else(|| seed.history_start(), |p| p.created);
    super::set_applying(&mut tx, true).await?;
    sqlx::query("UPDATE chat_participants SET created_at = ?1, updated_at = ?1")
        .bind(stamp(first))
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("restamp the local Chat participant: {e}"))?;
    super::set_applying(&mut tx, false).await?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(projects)
}

/// Adds the large channel to the large project, with the local person as its owner.
async fn insert_large_channel(
    tx: &mut Transaction<'_, Sqlite>,
    person_id: &str,
    project: &ProjectChat,
) -> Result<String, String> {
    let conversation_id = derived_id("conversation-seeded", &[names::LARGE_CHANNEL_NAME])
        .map_err(|error| error.message)?;
    let channel_id = derived_id("channel-seeded", &[names::LARGE_CHANNEL_NAME])
        .map_err(|error| error.message)?;
    let membership_key = ganbaru_chat::derived_keys::membership_key(&conversation_id, person_id)?;
    let at = stamp(project.created + Duration::minutes(1));
    sqlx::query(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES (?1, ?2, 'channel', ?3, ?3, ?3)",
    )
    .bind(&conversation_id)
    .bind(&project.id)
    .bind(&at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed the large channel conversation: {e}"))?;
    sqlx::query(
        "INSERT INTO chat_channels
            (id, project_id, conversation_id, name, topic, is_default, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'Busy channel with threads and reactions', 0, ?5, ?5)",
    )
    .bind(&channel_id)
    .bind(&project.id)
    .bind(&conversation_id)
    .bind(names::LARGE_CHANNEL_NAME)
    .bind(&at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed the large channel: {e}"))?;
    sqlx::query(
        "INSERT INTO chat_conversation_memberships
            (conversation_id, participant_id, sync_key, membership_role, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'owner', ?4, ?4)",
    )
    .bind(&conversation_id)
    .bind(person_id)
    .bind(&membership_key)
    .bind(&at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed the large channel membership: {e}"))?;
    Ok(conversation_id)
}

/// Messages to write into one channel conversation, spread between `start` and `end`.
struct ChannelPlan {
    conversation_id: String,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    messages: usize,
}

/// Writes the messages of `channel`: root messages, mentions that root reply threads, replies
/// to recent threads, and reactions.
async fn seed_messages(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    person_id: &str,
    channel: &ChannelPlan,
    progress: &mut Progress,
) -> Result<(), String> {
    let span = (channel.end - channel.start).num_seconds().max(1);
    let mut roots = 0usize;
    let mut replies: BTreeMap<String, usize> = BTreeMap::new();
    let mut open_threads: Vec<String> = Vec::new();
    for index in 0..channel.messages {
        let offset = span * (index as i64 + 1) / (channel.messages as i64 + 1);
        let at = stamp(channel.start + Duration::seconds(offset));
        let reply_to = if !open_threads.is_empty() && rng.chance(REPLY_PERCENT) {
            Some(rng.pick(&open_threads).clone())
        } else {
            None
        };
        let mentions = reply_to.is_none() && (index == 0 || rng.chance(MENTION_PERCENT));
        let order_key = match &reply_to {
            Some(thread_id) => {
                let position = replies.entry(thread_id.clone()).or_default();
                *position += 1;
                rank_key(*position)?
            }
            None => {
                roots += 1;
                rank_key(roots)?
            }
        };
        let text = rng.sentence(4, 18);
        let markdown = if mentions {
            format!("@{LOCAL_LABEL} {text}")
        } else {
            text
        };
        let message = MessageRow {
            item_id: creator_id(CONVERSATION_ITEM_ID_PREFIX, person_id, &rng.hex(8))
                .map_err(|error| error.message)?,
            revision_id: creator_id(MESSAGE_REVISION_ID_PREFIX, person_id, &rng.hex(8))
                .map_err(|error| error.message)?,
            conversation_id: &channel.conversation_id,
            reply_thread_id: reply_to.as_deref(),
            order_key,
            markdown,
            at,
        };
        insert_message(tx, person_id, &message).await?;
        if mentions {
            let reference_id = creator_id(MESSAGE_REFERENCE_ID_PREFIX, person_id, &rng.hex(8))
                .map_err(|error| error.message)?;
            insert_mention(tx, person_id, &message, &reference_id).await?;
            let thread_id = derived_id(REPLY_THREAD_ID_PREFIX, &[message.item_id.as_str()])
                .map_err(|error| error.message)?;
            insert_reply_thread(tx, &message, &thread_id).await?;
            open_threads.push(thread_id);
            if open_threads.len() > OPEN_THREADS {
                open_threads.remove(0);
            }
        }
        if rng.chance(REACTION_PERCENT) {
            let kinds = rng.range(1, 3) as usize;
            let first = rng.below(REACTIONS.len() as u64) as usize;
            for step in 0..kinds {
                let reaction = REACTIONS[(first + step) % REACTIONS.len()];
                insert_reaction(tx, person_id, &message, reaction).await?;
            }
        }
        progress.step();
    }
    Ok(())
}

/// One communication message with its single revision.
struct MessageRow<'a> {
    item_id: String,
    revision_id: String,
    conversation_id: &'a str,
    reply_thread_id: Option<&'a str>,
    order_key: String,
    markdown: String,
    at: String,
}

async fn insert_message(
    tx: &mut Transaction<'_, Sqlite>,
    person_id: &str,
    message: &MessageRow<'_>,
) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO chat_conversation_items
            (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
         VALUES (?, ?, ?, 'message', ?, ?)",
    )
    .bind(&message.item_id)
    .bind(message.conversation_id)
    .bind(message.reply_thread_id)
    .bind(&message.order_key)
    .bind(&message.at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed a Chat conversation item: {e}"))?;
    sqlx::query(
        "INSERT INTO chat_communication_messages
            (item_id, author_participant_id, author_label_snapshot, created_at)
         SELECT ?, participant.id, participant.display_name, ?
         FROM chat_participants participant WHERE participant.id = ?",
    )
    .bind(&message.item_id)
    .bind(&message.at)
    .bind(person_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed a Chat message: {e}"))?;
    sqlx::query(
        "INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown,
             rich_content_schema_version, rich_content_data, created_at)
         VALUES (?, ?, ?, 1, ?, ?)",
    )
    .bind(&message.revision_id)
    .bind(&message.item_id)
    .bind(&message.markdown)
    .bind(RICH_CONTENT)
    .bind(&message.at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed a Chat message revision: {e}"))?;
    sqlx::query("UPDATE chat_communication_messages SET current_revision_id = ? WHERE item_id = ?")
        .bind(&message.revision_id)
        .bind(&message.item_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Chat message's current revision: {e}"))?;
    Ok(())
}

/// Records the mention of the local person at the start of `message`.
async fn insert_mention(
    tx: &mut Transaction<'_, Sqlite>,
    person_id: &str,
    message: &MessageRow<'_>,
    reference_id: &str,
) -> Result<(), String> {
    let projection = format!("@{LOCAL_LABEL}");
    sqlx::query(
        "INSERT INTO chat_message_references
            (id, message_revision_id, reference_kind, label_snapshot,
             plain_text_projection, start_offset, end_offset, ordinal, created_at)
         VALUES (?, ?, 'participant', ?, ?, 0, ?, 0, ?)",
    )
    .bind(reference_id)
    .bind(&message.revision_id)
    .bind(LOCAL_LABEL)
    .bind(&projection)
    .bind(projection.chars().count() as i64)
    .bind(&message.at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed a Chat mention: {e}"))?;
    sqlx::query(
        "INSERT INTO chat_participant_reference_targets (reference_id, participant_id)
         VALUES (?, ?)",
    )
    .bind(reference_id)
    .bind(person_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed a Chat mention target: {e}"))?;
    Ok(())
}

async fn insert_reply_thread(
    tx: &mut Transaction<'_, Sqlite>,
    root: &MessageRow<'_>,
    thread_id: &str,
) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO chat_reply_threads
            (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4, ?4)",
    )
    .bind(thread_id)
    .bind(root.conversation_id)
    .bind(&root.item_id)
    .bind(&root.at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed a Chat reply thread: {e}"))?;
    Ok(())
}

async fn insert_reaction(
    tx: &mut Transaction<'_, Sqlite>,
    person_id: &str,
    message: &MessageRow<'_>,
    reaction: &str,
) -> Result<(), String> {
    let sync_key = ganbaru_chat::derived_keys::reaction_key(&message.item_id, person_id, reaction)?;
    sqlx::query(
        "INSERT INTO chat_message_reactions
            (message_item_id, person_id, emoji, sync_key, created_at)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&message.item_id)
    .bind(person_id)
    .bind(reaction)
    .bind(sync_key)
    .bind(&message.at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed a Chat reaction: {e}"))?;
    Ok(())
}

/// Moves every conversation and reply thread's last activity to its newest item, and stamps
/// the audience state, which its triggers write with the wall clock, at the conversation's
/// creation.
async fn settle_activity(tx: &mut Transaction<'_, Sqlite>) -> Result<(), String> {
    for statement in [
        "UPDATE chat_reply_threads SET
            last_activity_at = (SELECT max(item.created_at) FROM chat_conversation_items item
                                WHERE item.reply_thread_id = chat_reply_threads.id),
            updated_at = (SELECT max(item.created_at) FROM chat_conversation_items item
                          WHERE item.reply_thread_id = chat_reply_threads.id)
         WHERE EXISTS (SELECT 1 FROM chat_conversation_items item
                       WHERE item.reply_thread_id = chat_reply_threads.id)",
        "UPDATE chat_conversations SET
            last_activity_at = (SELECT max(item.created_at) FROM chat_conversation_items item
                                WHERE item.conversation_id = chat_conversations.id)
         WHERE EXISTS (SELECT 1 FROM chat_conversation_items item
                       WHERE item.conversation_id = chat_conversations.id)",
        "UPDATE chat_conversation_audience_state SET updated_at = (
            SELECT conversation.created_at FROM chat_conversations conversation
            WHERE conversation.id = chat_conversation_audience_state.conversation_id)",
    ] {
        sqlx::query(statement)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("settle Chat activity: {e}"))?;
    }
    Ok(())
}

/// Writes the agent threads, spread over the ordinary projects and the history, each with
/// [`super::SeedCounts::timeline_rows_per_thread`] timeline rows and its share of the provider
/// events.
async fn seed_agent_threads(seed: &Seed<'_>, projects: &[&ProjectChat]) -> Result<(), String> {
    let threads = seed.counts.agent_threads as usize;
    let rows = seed.counts.timeline_rows_per_thread();
    if !rows.is_multiple_of(ROWS_PER_TURN) {
        return Err(format!(
            "timeline rows per thread must be a multiple of {ROWS_PER_TURN}"
        ));
    }
    let turns = (rows / ROWS_PER_TURN) as usize;
    let total = seed.counts.provider_events as usize;
    let mut progress = Progress::new(seed.options, "agent thread", threads as u64);
    for index in 0..threads {
        let project = projects[index % projects.len()];
        let start = seed.at_fraction(index as u64, threads as u64);
        let events = share(total, threads, index);
        let fixed = turns * FIXED_EVENTS_PER_TURN as usize;
        let deltas = events.checked_sub(fixed).ok_or_else(|| {
            format!("{events} provider events cannot fill {turns} turns of an agent thread")
        })?;
        let thread_id = ChatThreadId::new(format!("seeded-thread-{index:04}"))
            .map_err(|_| "seeded thread id is not valid".to_string())?;
        insert_thread(seed, &thread_id, project, start).await?;
        let mut writer = EventWriter::new(thread_id, start);
        for turn in 0..turns {
            write_turn(seed, &mut writer, turn, share(deltas, turns, turn)).await?;
        }
        progress.step();
    }
    Ok(())
}

async fn insert_thread(
    seed: &Seed<'_>,
    thread_id: &ChatThreadId,
    project: &ProjectChat,
    start: DateTime<Utc>,
) -> Result<(), String> {
    let at = stamp(start);
    sqlx::query(
        "INSERT INTO chat_threads
            (id, project_id, working_folder_id, title, provider_family_id, provider_instance_id,
             continuation_group_id, safety_mode, interaction_mode, state,
             last_activity_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'ask_for_approval', 'build', 'idle', ?8, ?8, ?8)",
    )
    .bind(thread_id.as_str())
    .bind(&project.id)
    .bind(&project.working_folder_id)
    .bind(format!("Agent work {}", thread_id.as_str()))
    .bind(PROVIDER_FAMILY_ID)
    .bind(PROVIDER_INSTANCE_ID)
    .bind(format!("{}-continuation", thread_id.as_str()))
    .bind(&at)
    .execute(seed.pool)
    .await
    .map_err(|e| format!("seed an agent thread: {e}"))?;
    Ok(())
}

/// Writes one settled turn: [`ROWS_PER_TURN`] timeline rows, with `deltas` streamed text
/// deltas spread over its assistant messages before each completes.
async fn write_turn(
    seed: &Seed<'_>,
    writer: &mut EventWriter,
    turn: usize,
    deltas: usize,
) -> Result<(), String> {
    let turn_id = format!("{}-turn-{turn:04}", writer.thread_id.as_str());
    writer.append(seed, &turn_id, turn_started()).await?;
    let messages = MESSAGES_PER_TURN as usize;
    for slot in 0..ROWS_PER_TURN as usize {
        let message_index = slot / 2;
        if slot.is_multiple_of(2) && message_index < messages {
            let item_id = format!("{}-message-{turn:04}-{slot}", writer.thread_id.as_str());
            for delta in 0..share(deltas, messages, message_index) {
                let event = CanonicalEvent::ContentDelta(ContentDeltaEvent {
                    item_id: item_id.clone(),
                    stream_kind: ContentStreamKind::AssistantText,
                    content_index: 0,
                    delta: format!("token{delta} "),
                });
                writer.append(seed, &turn_id, event).await?;
            }
            let event = CanonicalEvent::ItemCompleted(ItemLifecycleEvent {
                item_id,
                kind: CanonicalItemKind::AssistantMessage,
                status: ActivityStatus::Completed,
                title: Some("Assistant message".to_string()),
                detail: Some(format!(
                    "Step {turn} is done: the checks pass and the change is ready."
                )),
                safe_metadata: None,
            });
            writer.append(seed, &turn_id, event).await?;
        } else if slot == ROWS_PER_TURN as usize - 1 {
            let plan_id = format!("{}-plan-{turn:04}", writer.thread_id.as_str());
            let markdown =
                format!("1. Inspect step {turn}\n2. Apply the change\n3. Run the checks");
            let delta = CanonicalEvent::ProposedPlanDelta(ProposedPlanDeltaEvent {
                plan_id: plan_id.clone(),
                delta: markdown.clone(),
                content_index: 0,
            });
            writer.append(seed, &turn_id, delta).await?;
            let completed = CanonicalEvent::ProposedPlanCompleted(ProposedPlanCompletedEvent {
                markdown,
                plan_id,
            });
            writer.append(seed, &turn_id, completed).await?;
        } else {
            let (kind, title) = ACTIVITY_KINDS[(turn + slot) % ACTIVITY_KINDS.len()];
            let event = CanonicalEvent::ItemCompleted(ItemLifecycleEvent {
                item_id: format!("{}-activity-{turn:04}-{slot}", writer.thread_id.as_str()),
                kind,
                status: ActivityStatus::Completed,
                title: Some(title.to_string()),
                detail: Some(format!("{title} finished for step {turn}")),
                safe_metadata: None,
            });
            writer.append(seed, &turn_id, event).await?;
        }
    }
    writer.append(seed, &turn_id, turn_completed()).await
}

fn turn_started() -> CanonicalEvent {
    CanonicalEvent::TurnStarted(TurnStartedEvent {
        provider_turn_id: None,
        state: ChatTurnState::Active,
        modes: TurnModeSnapshot {
            safety_mode: SafetyMode::AskForApproval,
            interaction_mode: InteractionMode::Build,
        },
        model_id: None,
        model_options: Vec::new(),
    })
}

fn turn_completed() -> CanonicalEvent {
    CanonicalEvent::TurnCompleted(TurnCompletedEvent {
        state: ChatTurnState::Completed,
        stop_reason: None,
        usage: None,
        changed_files: Vec::new(),
    })
}

/// Appends events with ids and times derived from the thread and a running count.
struct EventWriter {
    thread_id: ChatThreadId,
    start: DateTime<Utc>,
    count: i64,
}

impl EventWriter {
    fn new(thread_id: ChatThreadId, start: DateTime<Utc>) -> Self {
        Self {
            thread_id,
            start,
            count: 0,
        }
    }

    async fn append(
        &mut self,
        seed: &Seed<'_>,
        turn_id: &str,
        event: CanonicalEvent,
    ) -> Result<(), String> {
        let created_at = timestamp(self.start + Duration::seconds(self.count * EVENT_SECONDS))?;
        let event_id = ChatEventId::new(format!(
            "{}-event-{:06}",
            self.thread_id.as_str(),
            self.count
        ))
        .map_err(|_| "seeded Chat event id is not valid".to_string())?;
        self.count += 1;
        let request = AppendCanonicalEventRequest {
            runtime: CanonicalRuntimeEvent {
                schema_version: 1,
                event_id,
                provider_family_id: ProviderFamilyId::new(PROVIDER_FAMILY_ID)
                    .map_err(|_| "seeded provider family is not valid".to_string())?,
                provider_instance_id: ProviderInstanceId::new(PROVIDER_INSTANCE_ID)
                    .map_err(|_| "seeded provider instance is not valid".to_string())?,
                thread_id: self.thread_id.clone(),
                created_at: created_at.clone(),
                turn_id: Some(
                    ChatTurnId::new(turn_id)
                        .map_err(|_| "seeded Chat turn id is not valid".to_string())?,
                ),
                provider_turn_id: None,
                provider_item_id: None,
                provider_request_id: None,
                provider_task_id: None,
                provider_reference: None,
                event,
                redacted_diagnostic: None,
            },
            ingested_at: created_at,
            diagnostic_expires_at: None,
        };
        append_canonical_event(seed.pool, request)
            .await
            .map(|_| ())
            .map_err(|error| format!("seed a Chat provider event: {}", error.message))
    }
}

fn timestamp(at: DateTime<Utc>) -> Result<UtcTimestamp, String> {
    UtcTimestamp::new(stamp(at)).map_err(|_| "seeded Chat timestamp is not valid".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_of_every_profile_has_room_for_its_turns() {
        for profile in [
            super::super::SeedProfile::Tiny,
            super::super::SeedProfile::Y1,
            super::super::SeedProfile::Y4,
        ] {
            let counts = profile.counts();
            let rows = counts.timeline_rows_per_thread();
            assert_eq!(rows % ROWS_PER_TURN, 0, "{profile:?}");
            let turns = rows / ROWS_PER_TURN;
            let smallest = counts.provider_events / counts.agent_threads;
            assert!(
                smallest >= turns * FIXED_EVENTS_PER_TURN,
                "{profile:?}: {smallest} events cannot fill {turns} turns"
            );
        }
    }
}
