//! The other side of the Chat history: an agent that answers in reply threads and the local
//! person's read cursors.
//!
//! [`super::chat`] writes every message as the local person. This stage runs after every other
//! builder and gives about half of the replies to the built-in agent of one Codex model line, as
//! an agent's post in a thread leaves them: the agent authors the message, while its ids commit to
//! the person whose device posted it. Root messages stay with the local person, so every thread
//! can hold unread replies. The person then reads most channels up to a few days before the
//! anchor and leaves some never opened.
//!
//! The stage reads only seeded rows and its own random streams, so running it on a vault of
//! [`super::PREVIOUS_SEEDER_VERSION`] writes the same rows a fresh build holds. The agent's
//! replies have no work assignment or run behind them, unlike real ones.

use super::rng::stamp;
use super::{Seed, names};
use chrono::{DateTime, Duration, Utc};
use ganbaru_chat::derived_keys::{
    channel_membership_key, conversation_cursor_key, line_agent_id, membership_key,
    reply_cursor_key,
};
use sqlx::{Row, Sqlite, Transaction};

/// The provider family and model line of the answering agent, and the name its line gives it.
const AGENT_FAMILY: &str = "codex";
const AGENT_LINE: &str = "sol";
const AGENT_LABEL: &str = "Sol";
/// Percent of the messages inside reply threads the agent writes.
const AGENT_REPLY_PERCENT: u64 = 50;
/// Percent of the threads in a read channel whose replies the person also opened.
const OPENED_THREAD_PERCENT: u64 = 60;
/// The fewest and most minutes before the anchor at which the person last opened a channel.
const READ_BEFORE_ANCHOR_MINUTES: (i64, i64) = (2 * 24 * 60, 5 * 24 * 60);
/// The most minutes between the last reply the person read in a thread and opening the thread.
const THREAD_READ_DELAY_MINUTES: i64 = 180;
/// Of every [`CHANNEL_GROUP`] ordinary channels, the positions the person never opened. The group
/// is the number of ordinary channels of `y1`, so `y4` holds exactly four times as many.
const NEVER_OPENED: [usize; 2] = [1, 7];
const CHANNEL_GROUP: usize = 12;

/// The Chat participant id of the agent that answers in reply threads.
pub(super) fn agent_id() -> Result<String, String> {
    line_agent_id(AGENT_FAMILY, AGENT_LINE)
}

/// Whether the person never opened the channel of ordinary project `index`.
pub(super) fn never_opened(index: usize) -> bool {
    NEVER_OPENED.contains(&(index % CHANNEL_GROUP))
}

/// A channel that holds messages.
struct Channel {
    project_id: String,
    conversation_id: String,
    created_at: String,
    opened: bool,
}

/// Gives the agent its share of the replies and writes the person's read cursors.
pub(super) async fn seed(seed: &Seed<'_>) -> Result<(), String> {
    let agent = agent_id()?;
    let channels = channels(seed).await?;
    for channel in &channels {
        ganbaru_projects::agents::add_project_agent(
            seed.pool,
            &channel.project_id,
            &agent,
            Some(&seed.participant_id),
        )
        .await?;
    }
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    insert_agent(&mut tx, seed, &agent).await?;
    for channel in &channels {
        insert_membership(&mut tx, channel, &agent).await?;
    }
    assign_replies(&mut tx, seed, &agent).await?;
    let mut rng = seed.rng("chat read cursors");
    for channel in channels.iter().filter(|channel| channel.opened) {
        let (earliest, latest) = READ_BEFORE_ANCHOR_MINUTES;
        let read_at = seed.anchor() - Duration::minutes(rng.range(earliest, latest));
        read_channel(&mut tx, seed, channel, read_at).await?;
        read_threads(&mut tx, seed, &mut rng, channel, read_at).await?;
    }
    tx.commit().await.map_err(|e| e.to_string())
}

/// The channels with messages: one per ordinary project in project order, then the large one.
async fn channels(seed: &Seed<'_>) -> Result<Vec<Channel>, String> {
    let rows = sqlx::query(
        "SELECT channel.project_id, channel.conversation_id, channel.name, channel.created_at
         FROM chat_channels channel
         WHERE EXISTS (SELECT 1 FROM chat_conversation_items item
                       WHERE item.conversation_id = channel.conversation_id)
         ORDER BY channel.project_id = ?1, channel.project_id, channel.id",
    )
    .bind(names::LARGE_PROJECT_ID)
    .fetch_all(seed.pool)
    .await
    .map_err(|e| format!("read seeded Chat channels: {e}"))?;
    Ok(rows
        .iter()
        .enumerate()
        .map(|(index, row)| Channel {
            project_id: row.get("project_id"),
            conversation_id: row.get("conversation_id"),
            created_at: row.get("created_at"),
            opened: row.get::<String, _>("name") == names::LARGE_CHANNEL_NAME
                || !never_opened(index),
        })
        .collect())
}

/// Creates the agent at the history start, as listing a provider's agents does, and gives its
/// project roster rows the creation time of the project's channel instead of the wall clock.
async fn insert_agent(
    tx: &mut Transaction<'_, Sqlite>,
    seed: &Seed<'_>,
    agent: &str,
) -> Result<(), String> {
    let at = stamp(seed.history_start());
    sqlx::query(
        "INSERT INTO chat_participants (id, participant_kind, display_name, created_at, updated_at)
         VALUES (?1, 'ai_agent', ?2, ?3, ?3)",
    )
    .bind(agent)
    .bind(AGENT_LABEL)
    .bind(&at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed the Chat agent's participant: {e}"))?;
    sqlx::query(
        "INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?3)",
    )
    .bind(agent)
    .bind(AGENT_FAMILY)
    .bind(&at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed the Chat agent: {e}"))?;
    super::set_applying(tx, true).await?;
    sqlx::query(
        "UPDATE project_agents SET added_at = (
            SELECT min(channel.created_at) FROM chat_channels channel
            WHERE channel.project_id = project_agents.project_id)
         WHERE agent_id = ?",
    )
    .bind(agent)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restamp the project agents: {e}"))?;
    super::set_applying(tx, false).await
}

/// Adds the agent to `channel` when the channel was created.
async fn insert_membership(
    tx: &mut Transaction<'_, Sqlite>,
    channel: &Channel,
    agent: &str,
) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO chat_conversation_memberships
            (conversation_id, participant_id, sync_key, membership_role, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'member', ?4, ?4)",
    )
    .bind(&channel.conversation_id)
    .bind(agent)
    .bind(membership_key(&channel.conversation_id, agent)?)
    .bind(&channel.created_at)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed the Chat agent's membership: {e}"))?;
    sqlx::query(
        "INSERT INTO chat_agent_channel_memberships
            (conversation_id, agent_id, sync_key, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4)",
    )
    .bind(&channel.conversation_id)
    .bind(agent)
    .bind(channel_membership_key(&channel.conversation_id, agent)?)
    .bind(&channel.created_at)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| format!("seed the Chat agent's channel access: {e}"))
}

/// Makes the agent the author of its share of the replies. The author label is fixed once a
/// message exists, so the change runs marked as an apply. The mark also silences the search
/// trigger, so the search rows take the author's name in one pass here. The messages were
/// inserted by this vault's build, so their pending captures already cover the author.
async fn assign_replies(
    tx: &mut Transaction<'_, Sqlite>,
    seed: &Seed<'_>,
    agent: &str,
) -> Result<(), String> {
    let replies: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM chat_conversation_items WHERE reply_thread_id IS NOT NULL
         ORDER BY conversation_id, reply_thread_id, order_key, id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| format!("read seeded Chat replies: {e}"))?;
    let mut rng = seed.rng("chat agent replies");
    super::set_applying(tx, true).await?;
    for reply in replies {
        if !rng.chance(AGENT_REPLY_PERCENT) {
            continue;
        }
        sqlx::query(
            "UPDATE chat_communication_messages
             SET author_participant_id = ?, author_label_snapshot = ? WHERE item_id = ?",
        )
        .bind(agent)
        .bind(AGENT_LABEL)
        .bind(&reply)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed an agent's Chat reply: {e}"))?;
    }
    super::set_applying(tx, false).await?;
    sqlx::query(
        "UPDATE chat_communication_search_fts SET author_display_name = ?1
         WHERE message_item_id IN (
            SELECT item_id FROM chat_communication_messages WHERE author_participant_id = ?2)",
    )
    .bind(AGENT_LABEL)
    .bind(agent)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| format!("seed the agent's Chat search rows: {e}"))
}

/// Records that the person opened `channel` at `read_at`: the cursor holds the last root item of
/// that time.
async fn read_channel(
    tx: &mut Transaction<'_, Sqlite>,
    seed: &Seed<'_>,
    channel: &Channel,
    read_at: DateTime<Utc>,
) -> Result<(), String> {
    let at = stamp(read_at);
    sqlx::query(
        "INSERT INTO chat_conversation_read_cursors
            (conversation_id, participant_id, sync_key, last_read_order_key,
             last_read_item_id, updated_at)
         SELECT ?1, ?2, ?3, item.order_key, item.id, ?4 FROM chat_conversation_items item
         WHERE item.conversation_id = ?1 AND item.reply_thread_id IS NULL
           AND item.created_at <= ?4
         ORDER BY item.order_key DESC, item.id DESC LIMIT 1",
    )
    .bind(&channel.conversation_id)
    .bind(&seed.participant_id)
    .bind(conversation_cursor_key(
        &channel.conversation_id,
        &seed.participant_id,
    )?)
    .bind(&at)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| format!("seed a Chat read cursor: {e}"))
}

/// Records that the person opened a share of the threads of `channel`, each soon after the last
/// reply it held at `read_at`.
async fn read_threads(
    tx: &mut Transaction<'_, Sqlite>,
    seed: &Seed<'_>,
    rng: &mut super::rng::SplitMix64,
    channel: &Channel,
    read_at: DateTime<Utc>,
) -> Result<(), String> {
    // The rows arrive in reply order, so the last one of a thread is the last it held.
    let rows = sqlx::query(
        "SELECT reply_thread_id, order_key, id, created_at FROM chat_conversation_items
         WHERE conversation_id = ? AND reply_thread_id IS NOT NULL AND created_at <= ?
         ORDER BY reply_thread_id, order_key, id",
    )
    .bind(&channel.conversation_id)
    .bind(stamp(read_at))
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| format!("read seeded Chat threads: {e}"))?;
    let thread_of = |row: &sqlx::sqlite::SqliteRow| row.get::<String, _>("reply_thread_id");
    for (index, row) in rows.iter().enumerate() {
        let thread_id = thread_of(row);
        let last = rows
            .get(index + 1)
            .is_none_or(|next| thread_of(next) != thread_id);
        if !last || !rng.chance(OPENED_THREAD_PERCENT) {
            continue;
        }
        let replied_at: String = row.get("created_at");
        let replied = DateTime::parse_from_rfc3339(&replied_at)
            .map_err(|e| format!("seeded Chat reply time {replied_at}: {e}"))?
            .with_timezone(&Utc);
        let delay = Duration::minutes(rng.range(1, THREAD_READ_DELAY_MINUTES));
        sqlx::query(
            "INSERT INTO chat_reply_thread_read_cursors
                (reply_thread_id, participant_id, sync_key, last_read_order_key,
                 last_read_item_id, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&thread_id)
        .bind(&seed.participant_id)
        .bind(reply_cursor_key(&thread_id, &seed.participant_id)?)
        .bind(row.get::<String, _>("order_key"))
        .bind(row.get::<String, _>("id"))
        .bind(stamp((replied + delay).min(read_at)))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Chat thread read cursor: {e}"))?;
    }
    Ok(())
}
