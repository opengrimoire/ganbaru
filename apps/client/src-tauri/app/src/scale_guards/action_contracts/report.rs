//! Measured calls of one action and the JSON report of one run.

use super::instruments::{Counts, Recording};
use crate::scale_guards::actions::done;
use serde::Serialize;
use sqlx::SqlitePool;
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::future::Future;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Shape version of the report files; the compare command refuses another one.
const FORMAT_VERSION: u32 = 1;
/// Folder under the target directory that holds the report files.
const REPORT_DIR: &str = "action-contracts";
/// The build every sample comes from, for readers of the timing column.
const BUILD: &str = "cargo test profile: first-party crates unoptimized, SQLite and SQLx optimized";

/// What the backend calls of one action pass through.
///
/// Hooks slow a call down, so one pass either counts or times, never both.
pub(super) enum Calls {
    /// Records the costs of each call.
    Counted(Vec<CallCost>),
    /// Sums the time of the calls with their response serialization.
    Timed(Duration),
}

/// Costs of one backend call.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CallCost {
    /// The domain followed by the command or function.
    pub(super) name: &'static str,
    #[serde(flatten)]
    pub(super) counts: Counts,
    /// Bytes of the JSON response, zero for work that stays in the native process.
    pub(super) response_bytes: u64,
    /// False for work whose connection has no hooks yet, so only its time is known.
    pub(super) counted: bool,
    #[serde(skip)]
    pub(super) statements: Vec<String>,
}

impl Calls {
    /// Runs one backend call whose response crosses IPC.
    pub(super) async fn call<T: Serialize, E: Debug>(
        &mut self,
        pool: &SqlitePool,
        name: &'static str,
        work: impl Future<Output = Result<T, E>>,
    ) -> T {
        self.run(pool, name, work, serialized_bytes).await
    }

    /// Runs one backend call whose result stays in the native process.
    pub(super) async fn native<T, E: Debug>(
        &mut self,
        pool: &SqlitePool,
        name: &'static str,
        work: impl Future<Output = Result<T, E>>,
    ) -> T {
        self.run(pool, name, work, |_| 0).await
    }

    async fn run<T, E: Debug>(
        &mut self,
        pool: &SqlitePool,
        name: &'static str,
        work: impl Future<Output = Result<T, E>>,
        response_bytes: fn(&T) -> u64,
    ) -> T {
        match self {
            Self::Counted(calls) => {
                let recording = Recording::start(pool).await;
                let result = done(name, work.await);
                let (counts, statements) = recording.finish().await;
                calls.push(CallCost {
                    name,
                    counts,
                    response_bytes: response_bytes(&result),
                    counted: true,
                    statements,
                });
                result
            }
            Self::Timed(elapsed) => {
                let start = Instant::now();
                let result = done(name, work.await);
                std::hint::black_box(response_bytes(&result));
                *elapsed += start.elapsed();
                result
            }
        }
    }

    /// Runs work on a connection that does not exist yet, such as opening the pool: it counts
    /// toward the time only, and the report marks it.
    pub(super) async fn timed_only<T, E: Debug>(
        &mut self,
        name: &'static str,
        work: impl Future<Output = Result<T, E>>,
    ) -> T {
        let start = Instant::now();
        let result = done(name, work.await);
        match self {
            Self::Counted(calls) => calls.push(CallCost {
                name,
                counts: Counts::default(),
                response_bytes: 0,
                counted: false,
                statements: Vec::new(),
            }),
            Self::Timed(elapsed) => *elapsed += start.elapsed(),
        }
        result
    }
}

fn serialized_bytes<T: Serialize>(response: &T) -> u64 {
    serde_json::to_vec(response)
        .expect("serialize a command response")
        .len() as u64
}

/// Summed costs of one pass over an action.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PassCost {
    #[serde(flatten)]
    pub(super) counts: Counts,
    pub(super) response_bytes: u64,
    pub(super) response_rows: u64,
}

impl PassCost {
    pub(super) fn of(calls: &[CallCost], response_rows: u64) -> Self {
        let mut counts = Counts::default();
        for call in calls {
            counts += call.counts;
        }
        Self {
            counts,
            response_bytes: calls.iter().map(|call| call.response_bytes).sum(),
            response_rows,
        }
    }
}

/// One action of a report.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ActionReport {
    pub(super) id: &'static str,
    /// Whether the user sees a page, a window, or one item, so the cost should not grow with
    /// the age of the vault.
    pub(super) window_bounded: bool,
    /// What `response_rows` counts.
    pub(super) rows_are: &'static str,
    /// Whether the action reads the real clock, so its counts can move with the date.
    pub(super) wall_clock: bool,
    /// Costs of the second pass, after the first one paid for anything done once.
    pub(super) cost: PassCost,
    /// Costs of the first pass.
    pub(super) first_cost: PassCost,
    pub(super) median_ms: f64,
    pub(super) samples_ms: Vec<f64>,
    /// Sizes the action checked or reached, such as the page number.
    pub(super) facts: BTreeMap<&'static str, u64>,
    pub(super) calls: Vec<CallCost>,
}

/// The seeded vault a run read, so a comparison can refuse mixed seeds.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SeedIdentity {
    pub(super) version: u32,
    /// Text, because the number does not fit a JavaScript one.
    pub(super) seed: String,
    pub(super) anchor: String,
    pub(super) tables: BTreeMap<String, i64>,
}

/// The report of one run over one profile.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RunReport {
    format_version: u32,
    pub(super) profile: &'static str,
    build: &'static str,
    /// Timed passes behind each median.
    timed_passes: usize,
    pub(super) seed: SeedIdentity,
    pub(super) actions: Vec<ActionReport>,
}

impl RunReport {
    pub(super) fn new(
        profile: &'static str,
        timed_passes: usize,
        seed: SeedIdentity,
        actions: Vec<ActionReport>,
    ) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            profile,
            build: BUILD,
            timed_passes,
            seed,
            actions,
        }
    }

    /// Writes `<target>/action-contracts/<profile>-<label>.json` and returns its path.
    pub(super) fn write(&self, label: &str) -> PathBuf {
        let folder = target_dir().join(REPORT_DIR);
        std::fs::create_dir_all(&folder).expect("create the report folder");
        let path = folder.join(format!("{}-{label}.json", self.profile));
        let json = serde_json::to_vec_pretty(self).expect("serialize the report");
        std::fs::write(&path, json).expect("write the report");
        path
    }
}

/// The median of `samples`, which must not be empty.
pub(super) fn median(samples: &[f64]) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        f64::midpoint(sorted[middle - 1], sorted[middle])
    } else {
        sorted[middle]
    }
}

/// The Cargo target directory this test binary was built into.
fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || {
            std::env::current_exe()
                .expect("locate the test binary")
                .ancestors()
                .nth(3)
                .expect("the test binary lives under the target directory")
                .to_path_buf()
        },
        PathBuf::from,
    )
}

#[test]
fn the_median_of_an_even_count_is_the_middle_mean() {
    assert!((median(&[4.0, 1.0, 3.0, 2.0]) - 2.5).abs() < f64::EPSILON);
    assert!((median(&[9.0, 1.0, 5.0]) - 5.0).abs() < f64::EPSILON);
}
