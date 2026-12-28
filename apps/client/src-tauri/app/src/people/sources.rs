//! Where the names of people come from: the own profile, the contacts, and the member directory of
//! a shared space.

use super::store as contact_store;
use ganbaru_collaboration::{PeopleSources, PersonEntry, members_of_space};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::SpaceId;
use sqlx::{Row, SqlitePool};
use std::collections::BTreeMap;

/// The published member rows of `space`, keyed by person id.
async fn member_rows(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<BTreeMap<String, PersonEntry>, String> {
    let rows = sqlx::query(
        "SELECT person_id, name, hue FROM collaboration_space_members WHERE space_id = ?",
    )
    .bind(space.to_hex())
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read the member directory: {error}"))?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let hue = u16::try_from(row.get::<i64, _>("hue")).ok();
            (
                row.get::<String, _>("person_id"),
                PersonEntry {
                    name: row.get("name"),
                    hue,
                },
            )
        })
        .collect())
}

/// The people sources for viewing `space`: the own profile name, every contact, and
/// the directory rows the space's members published.
pub(crate) async fn people_sources(
    pool: &SqlitePool,
    own: Option<(PersonPublicKey, String)>,
    space: Option<SpaceId>,
    now_ms: i64,
) -> Result<PeopleSources, String> {
    let mut sources = PeopleSources {
        own: own.map(|(key, name)| (key, PersonEntry { name, hue: None })),
        ..PeopleSources::default()
    };
    for contact in contact_store::list_contacts(pool).await? {
        if let Ok(key) = PersonPublicKey::from_text(&contact.public_key) {
            sources.contacts.insert(
                key,
                PersonEntry {
                    name: contact.display_name,
                    hue: None,
                },
            );
        }
    }
    if let Some(space) = space {
        let rows = member_rows(pool, &space).await?;
        let members = members_of_space(pool, &space, now_ms)
            .await
            .map_err(|error| error.to_string())?;
        for member in members {
            if let Some(entry) = rows.get(&member.person.contact_id()) {
                sources
                    .members
                    .insert((space, member.person), entry.clone());
            }
        }
    }
    Ok(sources)
}
