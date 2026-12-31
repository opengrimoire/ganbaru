//! Zone names of iCalendar files, and wall clock conversion in the device and home zones.

use chrono::{DateTime, NaiveDateTime, Timelike, Utc};
use ganbaru_civil_time::{explicit_instant, instant_to_local};
use jiff::tz::TimeZone;

use super::time::{IcsTime, TimeBase};
use super::warnings::{IcsWarning, WarningLog};

/// Windows zone names, which Outlook writes as TZID, with their IANA names.
///
/// The names come from the CLDR windowsZones table.
const WINDOWS_ZONES: &[(&str, &str)] = &[
    ("UTC", "UTC"),
    ("GMT Standard Time", "Europe/London"),
    ("GMT", "Etc/GMT"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Romance Standard Time", "Europe/Paris"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("FLE Standard Time", "Europe/Kiev"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("Eastern Standard Time", "America/New_York"),
    ("Central Standard Time", "America/Chicago"),
    ("Mountain Standard Time", "America/Denver"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("US Eastern Standard Time", "America/Indianapolis"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("SA Eastern Standard Time", "America/Cayenne"),
    ("SA Pacific Standard Time", "America/Bogota"),
    ("SA Western Standard Time", "America/La_Paz"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("Argentina Standard Time", "America/Argentina/Buenos_Aires"),
    ("Pacific SA Standard Time", "America/Santiago"),
    ("Newfoundland Standard Time", "America/St_Johns"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("China Standard Time", "Asia/Shanghai"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("Taipei Standard Time", "Asia/Taipei"),
    ("India Standard Time", "Asia/Kolkata"),
    ("Sri Lanka Standard Time", "Asia/Colombo"),
    ("Pakistan Standard Time", "Asia/Karachi"),
    ("Iran Standard Time", "Asia/Tehran"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Arabic Standard Time", "Asia/Baghdad"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("AUS Central Standard Time", "Australia/Darwin"),
    ("E. Australia Standard Time", "Australia/Brisbane"),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("Cen. Australia Standard Time", "Australia/Adelaide"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
];

/// A zone with the name that is stored for it.
#[derive(Clone, Debug)]
pub(super) struct NamedZone {
    pub(super) name: String,
    pub(super) zone: TimeZone,
}

impl NamedZone {
    pub(super) fn utc() -> Self {
        Self {
            name: "UTC".to_string(),
            zone: TimeZone::UTC,
        }
    }

    /// Looks up an IANA zone name.
    pub(super) fn find(name: &str) -> Option<Self> {
        Some(Self {
            name: name.to_string(),
            zone: ganbaru_civil_time::zone(name).ok()?,
        })
    }
}

/// Resolves a TZID to an IANA zone. An unknown name becomes UTC with a warning.
pub(super) fn resolve_zone(tzid: &str, warnings: &mut WarningLog) -> NamedZone {
    let name = WINDOWS_ZONES
        .iter()
        .find(|(windows, _)| *windows == tzid)
        .map_or(tzid, |(_, iana)| iana);
    NamedZone::find(name).unwrap_or_else(|| {
        warnings.push_once(IcsWarning::UnknownTimezone(tzid.to_string()));
        NamedZone::utc()
    })
}

/// Epoch milliseconds of a date-time: exact for UTC, and to the minute for wall time in `wall_zone`.
pub(super) fn to_instant(time: &IcsTime, wall_zone: &TimeZone) -> Result<i64, String> {
    let wall = time.wall()?;
    match time.base {
        TimeBase::Utc => Ok(wall.and_utc().timestamp_millis()),
        TimeBase::Wall => explicit_instant(wall.with_second(0).unwrap_or(wall), wall_zone),
    }
}

/// Epoch milliseconds of a date-time with its seconds in any zone.
pub(super) fn to_exact_instant(time: &IcsTime, wall_zone: &TimeZone) -> Result<i64, String> {
    match time.base {
        TimeBase::Utc => Ok(time.wall()?.and_utc().timestamp_millis()),
        TimeBase::Wall => explicit_instant(time.wall()?, wall_zone),
    }
}

/// Wall clock of an instant in `zone`.
pub(super) fn to_wall(epoch_ms: i64, zone: &TimeZone) -> Result<NaiveDateTime, String> {
    instant_to_local(epoch_ms, zone)
}

/// Writes an instant as `YYYY-MM-DDTHH:MM:SSZ`.
pub(super) fn utc_text(epoch_ms: i64) -> Result<String, String> {
    Ok(utc(epoch_ms)?.format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

/// Writes an instant as `YYYY-MM-DDTHH:MM:SS.000Z`.
pub(super) fn utc_text_with_millis(epoch_ms: i64) -> Result<String, String> {
    Ok(utc(epoch_ms)?.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
}

fn utc(epoch_ms: i64) -> Result<DateTime<Utc>, String> {
    use chrono::Datelike;
    DateTime::from_timestamp_millis(epoch_ms)
        .filter(|instant| (0..=9999).contains(&instant.year()))
        .ok_or_else(|| format!("iCalendar instant {epoch_ms} is outside the supported range"))
}
