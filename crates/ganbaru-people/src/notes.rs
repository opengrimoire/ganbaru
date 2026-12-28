//! The people Notes shows: the names of history and conflict authors, and who mentioned the local
//! person.

use crate::{identity, profile, sources, store};
use chrono::{Duration, SecondsFormat};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_notes::guard::{self, Item};
use ganbaru_notes::mention_notifications::{self, RecentPersonMention};
use ganbaru_notes::people::NotesPeopleIndex;
use ganbaru_sync_contracts::SpaceId;
use ganbaru_vault::preferences::Preferences;
use sqlx::SqlitePool;

/// How many days back [`recent_mentions`] reads, the window Chat notices use.
const RECENT_MENTION_WINDOW_DAYS: i64 = 7;

/// Reads the people index for views of `page_id`, using the member directory of the space the
/// page lives in. A page whose space cannot be confirmed reads without a directory, so its
/// authors fall back to the viewer's contacts or unknown.
pub async fn index_of_page(
    pool: &SqlitePool,
    preferences: &Preferences,
    page_id: &str,
) -> Result<NotesPeopleIndex, String> {
    let space = guard::home_space(pool, &Item::page(page_id)).await?;
    index_of_space(pool, preferences, space).await
}

/// Reads the people index for views of a row living in `space`, or in a personal row when
/// `space` is `None`.
pub async fn index_of_space(
    pool: &SqlitePool,
    preferences: &Preferences,
    space: Option<SpaceId>,
) -> Result<NotesPeopleIndex, String> {
    let own = identity::load_identity_row(pool)
        .await?
        .and_then(|row| PersonPublicKey::from_text(&row.public_key).ok());
    let own_name = profile::read_profile(preferences)
        .await
        .ok()
        .map(|profile| profile.display_name);
    let named_own = own.zip(own_name);
    let now_ms = ganbaru_vault::now_utc().timestamp_millis();
    let sources = sources::people_sources(pool, named_own, space, now_ms).await?;
    Ok(NotesPeopleIndex::new(&sources, own.as_ref(), space))
}

/// The recent mentions of the local person that other people wrote in Notes, newest first, without
/// those of blocked people, each with the name this vault knows its author by.
pub async fn recent_mentions(pool: &SqlitePool) -> Result<Vec<RecentPersonMention>, String> {
    let since = (ganbaru_vault::now_utc() - Duration::days(RECENT_MENTION_WINDOW_DAYS))
        .to_rfc3339_opts(SecondsFormat::Millis, true);
    let blocked = store::blocked_keys(pool).await?;
    let mut mentions = mention_notifications::list_recent_person_mentions(pool, &since).await?;
    mentions.retain(|mention| !blocked.contains(&mention.author.to_text()));
    for mention in &mut mentions {
        mention.author_name = store::known_person_name(pool, &mention.author).await?;
    }
    Ok(mentions)
}
