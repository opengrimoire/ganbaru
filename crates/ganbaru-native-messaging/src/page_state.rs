//! What the extension popup shows: the app, its session, and the current site.

use chrono::{DateTime, Utc};
use ganbaru_distractions_authority::BlockingPhase;
use serde::Serialize;

use crate::rules::{decide_url, decide_url_with_limits, host_limits};
use crate::snapshot::{InactiveReason, StateSnapshot, accepted_runtime_at, should_enforce};

/// Whether the app is open and what it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum AppState {
    /// The app publishes no fresh state, so nothing is blocked.
    Closed,
    /// The app is open without a session.
    Idle,
    /// The last phase ended and the app has not published what follows.
    Changing,
    /// A phase is running or paused.
    Session,
}

/// The current phase with the time it has left.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SessionState {
    pub(super) phase: BlockingPhase,
    pub(super) paused: bool,
    /// Time left at the moment of the response.
    pub(super) remaining_ms: i64,
    /// Full length of the phase, or 0 when it is unknown.
    pub(super) total_ms: i64,
}

/// What ends access to a site right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum BlockCause {
    Rules,
    Limit,
}

/// The usage limit of a site that is closest to its end.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SiteLimit {
    /// `day` or `week`.
    pub(super) period: String,
    pub(super) used_seconds: i64,
    pub(super) limit_seconds: i64,
}

/// How the rules treat the site of the current tab.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SiteState {
    pub(super) host: String,
    /// `None` when the site is open now.
    pub(super) blocked_by: Option<BlockCause>,
    /// Phases in which the rules block this site, also while no session runs.
    pub(super) blocked_phases: Vec<BlockingPhase>,
    pub(super) limit: Option<SiteLimit>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PageState {
    pub(super) app: AppState,
    /// Whether browser blocking is turned on in the rules.
    pub(super) blocking_enabled: bool,
    pub(super) session: Option<SessionState>,
    /// `None` when the tab shows no web page.
    pub(super) site: Option<SiteState>,
}

/// Reads what the popup shows for one tab. It records nothing.
pub(super) fn page_state_at(
    snapshot: &StateSnapshot,
    host: Option<&str>,
    url: Option<&str>,
    checked_at: DateTime<Utc>,
) -> PageState {
    let status = accepted_runtime_at(snapshot.runtime.as_ref(), checked_at);
    let session = status.active_phase().map(|active| SessionState {
        phase: active.phase,
        paused: active.is_paused(),
        remaining_ms: if active.is_paused() {
            active.remaining_seconds.saturating_mul(1000)
        } else {
            running_remaining_ms(snapshot, active.remaining_seconds, checked_at)
        },
        total_ms: active.total_seconds.max(0).saturating_mul(1000),
    });
    let app = match status.reason {
        None if session.is_some() => AppState::Session,
        None => AppState::Idle,
        // An expired file that names no phase holds nothing to wait for.
        Some(InactiveReason::ValidityExpired) => {
            let ended_phase = snapshot
                .runtime
                .as_ref()
                .and_then(|runtime| runtime.authority.active_phase());
            if ended_phase.is_some() {
                AppState::Changing
            } else {
                AppState::Idle
            }
        }
        Some(_) => AppState::Closed,
    };
    let site = host.map(|host| {
        let enforced = should_enforce(&snapshot.config, &status);
        let limit_state = snapshot.limit_state.as_ref();
        let blocked =
            decide_url_with_limits(host, url, &snapshot.config, limit_state, enforced).is_blocked();
        let matches_rules = decide_url(host, url, &snapshot.config).is_blocked();
        SiteState {
            host: host.to_string(),
            blocked_by: blocked.then_some(if enforced && matches_rules {
                BlockCause::Rules
            } else {
                BlockCause::Limit
            }),
            blocked_phases: BlockingPhase::ALL
                .into_iter()
                .filter(|phase| {
                    snapshot.config.enabled
                        && matches_rules
                        && snapshot.config.blocking.blocks_phase(*phase)
                })
                .collect(),
            limit: host_limits(host, &snapshot.config, limit_state)
                .min_by_key(|(_, total)| total.remaining_seconds)
                .map(|(_, total)| SiteLimit {
                    period: total.period.clone(),
                    used_seconds: total.used_seconds,
                    limit_seconds: total.limit_seconds,
                }),
        }
    });
    PageState {
        app,
        blocking_enabled: snapshot.config.enabled,
        session,
        site,
    }
}

/// Time left in a running phase, aged by the time since the app wrote the file.
fn running_remaining_ms(
    snapshot: &StateSnapshot,
    remaining_seconds: i64,
    checked_at: DateTime<Utc>,
) -> i64 {
    let age_ms = snapshot
        .runtime
        .as_ref()
        .and_then(|runtime| DateTime::parse_from_rfc3339(&runtime.updated_at).ok())
        .map_or(0, |updated_at| {
            checked_at.timestamp_millis() - updated_at.timestamp_millis()
        });
    remaining_seconds
        .saturating_mul(1000)
        .saturating_sub(age_ms)
        .max(0)
}
