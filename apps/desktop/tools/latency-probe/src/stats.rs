//! Percentiles of the samples, and frames from damage events.

use serde::Serialize;
use std::time::{Duration, Instant};

/// Damage events closer than this belong to one frame, because a toolkit can report one frame in several rectangles.
const SAME_FRAME: Duration = Duration::from_millis(2);

/// The numbers of one run, in milliseconds.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Summary {
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
}

/// Summarizes samples with the nearest-rank method. No samples give zeros.
pub fn summarize(samples: &[f64]) -> Summary {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |percent: usize| {
        let rank = (sorted.len() * percent).div_ceil(100).max(1);
        sorted.get(rank - 1).copied().unwrap_or_default()
    };
    Summary {
        p50: at(50),
        p95: at(95),
        max: at(100),
    }
}

/// The start of each frame in a list of damage times.
pub fn frame_starts(damage: &[Instant]) -> Vec<Instant> {
    let mut frames = Vec::new();
    let mut previous: Option<Instant> = None;
    for &time in damage {
        if previous.is_none_or(|previous| time.duration_since(previous) >= SAME_FRAME) {
            frames.push(time);
        }
        previous = Some(time);
    }
    frames
}

/// The milliseconds between neighbors.
pub fn intervals(times: &[Instant]) -> Vec<f64> {
    times
        .windows(2)
        .map(|pair| pair[1].duration_since(pair[0]).as_secs_f64() * 1_000.0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_use_the_nearest_rank() {
        let samples: Vec<f64> = (1..=200).rev().map(f64::from).collect();
        assert_eq!(
            summarize(&samples),
            Summary {
                p50: 100.0,
                p95: 190.0,
                max: 200.0
            }
        );
        assert_eq!(
            summarize(&[7.0]),
            Summary {
                p50: 7.0,
                p95: 7.0,
                max: 7.0
            }
        );
        assert_eq!(summarize(&[]), Summary::default());
    }

    #[test]
    fn rectangles_of_one_frame_count_once() {
        let start = Instant::now();
        let at = |micros| start + Duration::from_micros(micros);
        let damage = [
            at(0),
            at(400),
            at(1_900),
            at(3_500),
            at(16_000),
            at(16_100),
            at(33_000),
        ];
        let frames = frame_starts(&damage);
        assert_eq!(frames, [at(0), at(16_000), at(33_000)]);
        assert_eq!(intervals(&frames), [16.0, 17.0]);
    }
}
