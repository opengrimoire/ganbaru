use std::f64::consts::TAU;

use super::*;

const SEED: u64 = 0x5eed;
/// The rain itself, near and far.
const RAIN: [LayerKind; 3] = [
    LayerKind::RainDistant,
    LayerKind::RainSteady,
    LayerKind::RainHeavy,
];
/// Drops on something near the listener, without the rain around it.
const SURFACES: [LayerKind; 3] = [
    LayerKind::RainLeaves,
    LayerKind::RainWindow,
    LayerKind::RainDripping,
];

fn listen(kind: LayerKind, seed: u64, seconds: usize, strength: f32) -> Vec<Frame> {
    let mut generator = Generator::new(kind, seed);
    let mut block = [[0.0; 2]; BLOCK_FRAMES];
    let mut frames = Vec::new();
    while frames.len() < seconds * SAMPLE_RATE as usize {
        generator.render(&mut block, strength);
        frames.extend_from_slice(&block);
    }
    frames
}

/// One ear, through a band about an octave wide around `frequency`.
fn band(frames: &[Frame], ear: usize, frequency: f64) -> Vec<f64> {
    let (sin, cos) = (TAU * frequency / f64::from(SAMPLE_RATE)).sin_cos();
    let alpha = sin / 2.8;
    let scale = 1.0 / (1.0 + alpha);
    let mut state = [0.0; 2];
    frames
        .iter()
        .map(|frame| {
            let input = alpha * scale * f64::from(frame[ear]);
            let output = input + state[0];
            state[0] = 2.0 * cos * scale * output + state[1];
            state[1] = -input - (1.0 - alpha) * scale * output;
            output
        })
        .collect()
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn power(samples: &[f64]) -> f64 {
    samples.iter().map(|sample| sample * sample).sum::<f64>() / samples.len() as f64
}

/// How sparse a sound is: 3 for even noise, and more when it comes in separate events.
fn kurtosis(samples: &[f64]) -> f64 {
    let fourth = samples.iter().map(|sample| sample.powi(4)).sum::<f64>() / samples.len() as f64;
    fourth / power(samples).powi(2)
}

fn correlation(left: &[f64], right: &[f64]) -> f64 {
    let shared = left.iter().zip(right).map(|(a, b)| a * b).sum::<f64>() / left.len() as f64;
    shared / (power(left) * power(right)).sqrt()
}

#[test]
fn every_kind_has_its_own_stored_name() {
    for kind in LayerKind::ALL {
        assert_eq!(LayerKind::from_name(kind.as_str()), Some(kind));
    }
    assert_eq!(LayerKind::from_name("rain"), None);
    assert_eq!(LayerKind::from_name(""), None);
}

#[test]
fn a_seed_always_gives_the_same_sound_and_another_seed_does_not() {
    for kind in LayerKind::ALL {
        let sound = listen(kind, SEED, 12, 1.0);
        assert_eq!(sound, listen(kind, SEED, 12, 1.0), "{}", kind.as_str());
        assert_ne!(sound, listen(kind, SEED + 1, 12, 1.0), "{}", kind.as_str());
    }
}

#[test]
fn every_kind_is_heard_in_both_ears_and_stays_in_range_at_its_strongest() {
    for kind in LayerKind::ALL {
        let frames = listen(kind, SEED, 20, gain(HIGHEST_DECIBELS));
        for ear in 0..2 {
            let samples: Vec<f64> = frames.iter().map(|frame| f64::from(frame[ear])).collect();
            let peak = samples.iter().fold(0.0_f64, |peak, sample| {
                assert!(sample.is_finite(), "{}", kind.as_str());
                peak.max(sample.abs())
            });
            let offset = samples.iter().sum::<f64>() / samples.len() as f64;
            assert!(
                (0.05..=1.0).contains(&peak),
                "{}: peak {peak}",
                kind.as_str()
            );
            assert!(offset.abs() < 0.01, "{}: offset {offset}", kind.as_str());
        }
    }
}

#[test]
fn rain_is_made_of_drops_instead_of_even_noise() {
    let noise = listen(LayerKind::Pink, SEED, 20, 1.0);
    assert!((kurtosis(&band(&noise, 0, 2_000.0)) - 3.0).abs() < 0.3);
    for kind in RAIN {
        let sparseness = kurtosis(&band(&listen(kind, SEED, 20, 1.0), 0, 2_000.0));
        assert!(sparseness > 3.5, "{}: {sparseness}", kind.as_str());
    }
}

/// How much a sound rises above the pauses between its events, in decibels.
fn contrast(frames: &[Frame], frequency: f64) -> f64 {
    let mut levels = envelope(frames, frequency);
    levels.sort_by(f64::total_cmp);
    decibels(levels[levels.len() * 99 / 100]) - decibels(levels[levels.len() / 5])
}

#[test]
fn a_surface_is_only_the_drops_on_it_and_not_the_rain_around_it() {
    let contrast_of = |kind| contrast(&listen(kind, SEED, 20, 1.0), 1_000.0);
    let rain = RAIN.map(contrast_of).into_iter().fold(0.0, f64::max);
    for kind in SURFACES {
        let surface = contrast_of(kind);
        assert!(surface > rain + 2.5, "{}: {surface} {rain}", kind.as_str());
    }
}

/// Frames in a step of 1 ms.
const STEP: usize = SAMPLE_RATE as usize / 1_000;
/// Drops that a typical one is taken from.
const DROPS: usize = 30;

/// The steps in which the drops that stand out most begin.
fn clearest_drops(sound: &[f64]) -> Vec<usize> {
    let steps: Vec<f64> = sound.chunks_exact(STEP).map(power).collect();
    let mut drops: Vec<(f64, usize)> = (45..steps.len() - 25)
        .filter(|&at| steps[at - 25..at + 25].iter().all(|it| *it <= steps[at]))
        .map(|at| (steps[at] / mean(&steps[at - 45..at - 4]), at))
        .collect();
    drops.sort_by(|first, second| second.0.total_cmp(&first.0));
    drops[..DROPS].iter().map(|&(_, at)| at).collect()
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// Share of the energy of a clear drop that sits in one narrow band. A note puts most of it there,
/// and a splash spreads it.
fn tone_share(frames: &[Frame]) -> f64 {
    const LENGTH: usize = 1_024;
    let sound: Vec<f64> = frames.iter().map(|frame| f64::from(frame[0])).collect();
    let share = |step: usize| {
        let drop = &sound[step * STEP..step * STEP + LENGTH];
        let spectrum: Vec<f64> = (5..170)
            .map(|bin| {
                let turn = TAU * f64::from(bin) / LENGTH as f64;
                let (mut sines, mut cosines) = (0.0, 0.0);
                for (index, sample) in drop.iter().enumerate() {
                    let (sine, cosine) = (turn * index as f64).sin_cos();
                    let faded = sample * (1.0 - index as f64 / LENGTH as f64);
                    sines += sine * faded;
                    cosines += cosine * faded;
                }
                sines * sines + cosines * cosines
            })
            .collect();
        let narrow = spectrum.windows(3).map(|bins| bins.iter().sum::<f64>());
        narrow.fold(0.0, f64::max) / spectrum.iter().sum::<f64>()
    };
    median(clearest_drops(&sound).into_iter().map(share).collect())
}

#[test]
fn drops_on_a_surface_have_no_note() {
    // A note makes a drop sound like plastic.
    for (kind, most) in [
        (LayerKind::RainDripping, 0.17),
        (LayerKind::RainLeaves, 0.17),
        (LayerKind::RainWindow, 0.27),
    ] {
        let share = tone_share(&listen(kind, SEED, 30, 1.0));
        assert!(share < most, "{}: {share}", kind.as_str());
    }
}

#[test]
fn drops_on_a_surface_are_over_at_once() {
    // A blow that rings on sounds like metal.
    for kind in SURFACES {
        let sound = band(&listen(kind, SEED, 30, 1.0), 0, 1_000.0);
        let level = |from: usize, to: usize| decibels(power(&sound[from * STEP..to * STEP]));
        let fall = median(
            clearest_drops(&sound)
                .into_iter()
                .map(|step| level(step, step + 3) - level(step + 8, step + 14))
                .collect(),
        );
        assert!(fall > 8.0, "{}: {fall} dB", kind.as_str());
    }
}

#[test]
fn a_window_sounds_duller_than_pavement_and_leaves() {
    let dullness = |kind| {
        let frames = listen(kind, SEED, 20, 1.0);
        decibels(power(&band(&frames, 0, 500.0))) - decibels(power(&band(&frames, 0, 5_000.0)))
    };
    let window = dullness(LayerKind::RainWindow);
    for light in [LayerKind::RainDripping, LayerKind::RainLeaves] {
        let light = dullness(light);
        assert!(window > light + 6.0, "{window} {light}");
    }
}

#[test]
fn leaves_stay_far_under_the_rain_that_falls_on_them() {
    let level = |kind| {
        let frames = listen(kind, SEED, 20, 1.0);
        decibels(power(
            &frames
                .iter()
                .map(|frame| f64::from(frame[0]))
                .collect::<Vec<_>>(),
        ))
    };
    let (rain, leaves) = (level(LayerKind::RainSteady), level(LayerKind::RainLeaves));
    assert!(leaves < rain - 10.0, "{leaves} {rain}");
}

#[test]
fn no_two_layers_sound_alike() {
    // Color, as the level of each octave against the whole, and how separate its events are.
    let portrait = |kind| {
        let frames = listen(kind, SEED, 30, 1.0);
        let octaves = [125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0]
            .map(|frequency| decibels(power(&band(&frames, 0, frequency))));
        let middle = mean(&octaves);
        let mut portrait: Vec<f64> = octaves.iter().map(|level| level - middle).collect();
        portrait.push(contrast(&frames, 1_000.0));
        portrait
    };
    let portraits: Vec<(LayerKind, Vec<f64>)> = LayerKind::ALL
        .into_iter()
        .map(|kind| (kind, portrait(kind)))
        .collect();
    for (index, (kind, first)) in portraits.iter().enumerate() {
        for (other, second) in &portraits[index + 1..] {
            let differences: Vec<f64> = first
                .iter()
                .zip(second)
                .map(|(a, b)| (a - b).powi(2))
                .collect();
            let difference = mean(&differences).sqrt();
            assert!(
                difference > 1.8,
                "{} and {}: {difference} dB",
                kind.as_str(),
                other.as_str()
            );
        }
    }
}

#[test]
fn rain_has_a_body_under_its_hiss() {
    // Sharp highs without a body are what makes noise sound like frying.
    for kind in RAIN.into_iter().chain(SURFACES) {
        let frames = listen(kind, SEED, 20, 1.0);
        let body = power(&band(&frames, 0, 900.0));
        let hiss = power(&band(&frames, 0, 9_000.0));
        assert!(body > 2.0 * hiss, "{}: {body} {hiss}", kind.as_str());
    }
}

#[test]
fn rain_surrounds_the_listener() {
    for kind in RAIN.into_iter().chain(SURFACES) {
        let frames = listen(kind, SEED, 20, 1.0);
        let highs = correlation(&band(&frames, 0, 5_000.0), &band(&frames, 1, 5_000.0));
        assert!(highs.abs() < 0.3, "{}: {highs}", kind.as_str());
    }
}

#[test]
fn layers_are_about_as_loud_as_others_of_their_kind() {
    let loudness = |kind| {
        let frames = listen(kind, SEED, 20, 1.0);
        let samples: Vec<f64> = frames.iter().map(|frame| f64::from(frame[0])).collect();
        10.0 * power(&samples).log10()
    };
    let steady = RAIN.into_iter().chain([LayerKind::Stream]);
    // Separate drops with rests between them are less on average, with peaks as high.
    let limits = steady
        .map(|kind| (kind, -24.0..=-17.0))
        .chain(SURFACES.map(|kind| (kind, -39.0..=-22.0)));
    for (kind, limits) in limits {
        let level = loudness(kind);
        assert!(limits.contains(&level), "{}: {level} dB", kind.as_str());
    }
}

#[test]
fn stronger_rain_gets_brighter_as_well_as_louder() {
    let calm = listen(LayerKind::RainSteady, SEED, 20, gain(-6.0));
    let strong = listen(LayerKind::RainSteady, SEED, 20, gain(6.0));
    let rise = |frequency| {
        10.0 * (power(&band(&strong, 0, frequency)) / power(&band(&calm, 0, frequency))).log10()
    };
    assert!(rise(200.0) > 6.0);
    assert!(rise(5_000.0) > rise(200.0) + 1.0);
}

#[test]
fn rain_keeps_its_level_over_a_long_time() {
    let frames = listen(LayerKind::RainSteady, SEED, 120, 1.0);
    let (first, last) = frames.split_at(frames.len() / 2);
    let change = 10.0 * (power(&band(last, 0, 900.0)) / power(&band(first, 0, 900.0))).log10();
    assert!(change.abs() < 1.5, "{change} dB");
}

/// Level changes of ten minutes at 100 steps per second.
fn weather(seed: u64, amount: f32) -> Vec<f32> {
    let mut variation = Variation::new(seed);
    (0..60_000)
        .map(|_| variation.advance(0.01, amount))
        .collect()
}

#[test]
fn a_layer_without_variation_keeps_its_level() {
    assert!(weather(SEED, 0.0).iter().all(|level| *level == 0.0));
}

#[test]
fn variation_swells_and_lulls_within_its_limits_without_jumps() {
    let levels = weather(SEED, 1.0);
    assert!(
        levels
            .iter()
            .all(|level| (LOWEST_DECIBELS..=HIGHEST_DECIBELS).contains(level))
    );
    assert!(levels.iter().any(|level| *level > 4.0));
    assert!(levels.iter().any(|level| *level < -8.0));
    // The mean stays near the level the user chose.
    let mean = levels.iter().sum::<f32>() / levels.len() as f32;
    assert!(mean.abs() < 1.5, "{mean} dB");
    let jump = levels
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max);
    assert!(jump < 0.4, "{jump} dB");
}

#[test]
fn less_variation_moves_less_at_the_same_moments() {
    let full = weather(SEED, 1.0);
    let half = weather(SEED, 0.5);
    assert!(
        full.iter()
            .zip(&half)
            .all(|(full, half)| (full * 0.5 - half).abs() < 1e-4)
    );
}

#[test]
fn layers_with_other_seeds_do_not_move_together() {
    let first: Vec<f64> = weather(1, 1.0).into_iter().map(f64::from).collect();
    let second: Vec<f64> = weather(2, 1.0).into_iter().map(f64::from).collect();
    assert!(correlation(&first, &second).abs() < 0.4);
}

/// Power of one ear in steps of 15 ms, through a band around `frequency`.
fn envelope(frames: &[Frame], frequency: f64) -> Vec<f64> {
    band(frames, 0, frequency)
        .chunks_exact(SAMPLE_RATE as usize * 15 / 1_000)
        .map(power)
        .collect()
}

fn decibels(power: f64) -> f64 {
    10.0 * power.max(1e-15).log10()
}

#[test]
fn thunder_rolls_in_claps_instead_of_swelling_like_noise() {
    let sounding_roughness = |envelope: &[f64]| {
        let seconds: Vec<&[f64]> = envelope.chunks_exact(66).collect();
        let loudest = seconds
            .iter()
            .map(|second| mean(second))
            .fold(0.0, f64::max);
        let roughness: Vec<f64> = seconds
            .iter()
            .filter(|second| mean(second) > loudest / 100.0)
            .map(|second| {
                let levels: Vec<f64> = second.iter().map(|power| decibels(*power)).collect();
                let middle = mean(&levels);
                let spread: Vec<f64> = levels
                    .iter()
                    .map(|level| (level - middle).powi(2))
                    .collect();
                mean(&spread).sqrt()
            })
            .collect();
        mean(&roughness)
    };
    let noise = envelope(&listen(LayerKind::Brown, SEED, 20, 1.0), 500.0);
    let thunder = envelope(&listen(LayerKind::Thunder, SEED, 90, 1.0), 500.0);
    let (noise, thunder) = (sounding_roughness(&noise), sounding_roughness(&thunder));
    assert!(thunder > 1.4 * noise, "{thunder} dB against {noise} dB");
}

#[test]
fn thunder_gets_duller_as_it_rolls_away() {
    // Every strike has its own shape, so the rule shows in the mean of several.
    let dulling: Vec<f64> = (0..8)
        .map(|seed| {
            let frames = listen(LayerKind::Thunder, seed, 24, 1.0);
            let (lows, highs) = (envelope(&frames, 125.0), envelope(&frames, 1_000.0));
            let start = lows.iter().position(|power| *power > 1e-8).unwrap();
            let brightness = |seconds: usize| {
                let from = start + seconds * 66;
                let range = from..from + 4 * 66;
                decibels(mean(&highs[range.clone()])) - decibels(mean(&lows[range]))
            };
            brightness(0) - brightness(8)
        })
        .collect();
    assert!(mean(&dulling) > 3.0, "{dulling:?}");
}

#[test]
fn thunder_approaches_before_it_is_loud_and_rests_after_it() {
    // Two thirds of a second before a clap, and the 60 ms in which a sudden sound startles.
    const BEFORE: usize = 45;
    const MOMENT: usize = 4;
    for seed in 0..6 {
        let levels = envelope(&listen(LayerKind::Thunder, seed, 90, 1.0), 250.0);
        let moments: Vec<f64> = levels.windows(MOMENT).map(mean).collect();
        let loudest = moments.iter().copied().fold(0.0, f64::max);
        for (index, before) in moments.windows(BEFORE).enumerate() {
            let Some(now) = moments.get(index + BEFORE + MOMENT) else {
                break;
            };
            let rise = decibels(*now) - decibels(before.iter().copied().fold(0.0, f64::max));
            assert!(
                *now < loudest / 4.0 || rise < 14.0,
                "seed {seed}: {rise} dB after {index}"
            );
        }
        let quiet = moments
            .split(|power| *power > loudest * 1e-4)
            .map(<[f64]>::len);
        assert!(quiet.max().unwrap() > 300, "seed {seed}");
    }
}

/// The seconds at which a layer starts after a rest, within `seconds`.
fn starts(kind: LayerKind, seed: u64, seconds: usize, pause: impl Fn(usize) -> f32) -> Vec<f64> {
    const SILENCE: f32 = 1e-5;
    let mut generator = Generator::new(kind, seed);
    let mut block = [[0.0; 2]; BLOCK_FRAMES];
    let mut starts = Vec::new();
    let mut quiet_blocks = usize::MAX;
    let blocks_per_second = SAMPLE_RATE as usize / BLOCK_FRAMES;
    for index in 0..seconds * blocks_per_second {
        generator.set_pause(pause(index / blocks_per_second));
        generator.render(&mut block, 1.0);
        if block.iter().flatten().all(|sample| sample.abs() < SILENCE) {
            quiet_blocks = quiet_blocks.saturating_add(1);
        } else {
            if quiet_blocks > blocks_per_second {
                starts.push(index as f64 / blocks_per_second as f64);
            }
            quiet_blocks = 0;
        }
    }
    starts
}

#[test]
fn a_long_pause_makes_thunder_rare_but_not_absent() {
    const HOUR: usize = 3_600;
    for seed in 0..3 {
        let rare = starts(LayerKind::Thunder, seed, HOUR, |_| 600.0);
        assert!((3..=12).contains(&rare.len()), "seed {seed}: {rare:?}");
        assert!(rare[0] < 200.0, "seed {seed}: {rare:?}");
        let shortest = rare.windows(2).map(|pair| pair[1] - pair[0]);
        assert!(shortest.fold(f64::MAX, f64::min) > 200.0, "{rare:?}");
    }
}

#[test]
fn a_shorter_pause_also_shortens_the_rest_that_is_under_way() {
    let changed_at = 120;
    let rare = starts(LayerKind::Thunder, SEED, 240, |_| 1_800.0);
    let hastened = starts(LayerKind::Thunder, SEED, 240, |second| {
        if second < changed_at { 1_800.0 } else { 15.0 }
    });
    let after = |starts: &[f64]| {
        let changed_at = changed_at as f64;
        starts.iter().filter(|start| **start > changed_at).count()
    };
    assert!(after(&hastened) >= 2, "{hastened:?}");
    assert!(after(&hastened) > after(&rare), "{rare:?} {hastened:?}");
}

#[test]
fn an_owl_calls_as_often_as_its_usual_pause_says() {
    const QUARTER_HOUR: usize = 900;
    let usual = starts(LayerKind::Owl, SEED, QUARTER_HOUR, |_| 30.0).len();
    let rare = starts(LayerKind::Owl, SEED, QUARTER_HOUR, |_| 300.0);
    assert!(rare[0] < 120.0, "{rare:?}");
    assert!(usual > 3 * rare.len(), "{usual} {rare:?}");
}

#[test]
fn places_and_machines_never_fall_silent() {
    for kind in [
        LayerKind::Crickets,
        LayerKind::Fire,
        LayerKind::Ventilation,
        LayerKind::Train,
    ] {
        let frames = listen(kind, SEED, 60, 1.0);
        let seconds: Vec<f64> = frames
            .chunks(SAMPLE_RATE as usize)
            .map(|second| {
                let samples: Vec<f64> = second.iter().map(|frame| f64::from(frame[0])).collect();
                decibels(power(&samples))
            })
            .collect();
        let quietest = seconds.iter().copied().fold(f64::MAX, f64::min);
        assert!(
            quietest > median(seconds) - 10.0,
            "{}: {quietest} dB",
            kind.as_str()
        );
    }
}

#[test]
fn animals_are_heard_without_the_place_around_them() {
    // Songs are narrow, so an octave without one holds next to nothing.
    for (kind, song, elsewhere) in [
        (LayerKind::Birds, 3_500.0, 300.0),
        (LayerKind::Crickets, 4_500.0, 500.0),
        (LayerKind::Owl, 400.0, 6_000.0),
    ] {
        let frames = listen(kind, SEED, 30, 1.0);
        let [song, elsewhere] =
            [song, elsewhere].map(|frequency| decibels(power(&band(&frames, 0, frequency))));
        assert!(
            song > elsewhere + 10.0,
            "{}: {song} {elsewhere}",
            kind.as_str()
        );
    }
}

#[test]
fn a_fire_has_a_body_under_its_crackle() {
    let frames = listen(LayerKind::Fire, SEED, 30, 1.0);
    let body = decibels(power(&band(&frames, 0, 125.0)));
    let crackle = band(&frames, 0, 5_000.0);
    assert!(body > decibels(power(&crackle)) + 3.0);
    assert!(kurtosis(&crackle) > 20.0, "separate snaps, not a hiss");
}

/// Loudness of each second, in decibels, through an octave around `frequency`.
fn seconds_at(frames: &[Frame], frequency: f64) -> Vec<f64> {
    band(frames, 0, frequency)
        .chunks_exact(SAMPLE_RATE as usize)
        .map(|second| decibels(power(second)))
        .collect()
}

#[test]
fn talk_goes_on_quietly_without_gaps_or_outbursts() {
    let levels = seconds_at(&listen(LayerKind::Conversation, SEED, 120, 1.0), 500.0);
    let usual = median(levels.clone());
    let silent = levels.iter().filter(|level| **level < usual - 15.0).count();
    let loudest = levels.iter().copied().fold(f64::MIN, f64::max);
    assert!(silent <= 6, "{silent} silent seconds");
    assert!(loudest < usual + 9.0, "{loudest} over {usual}");
}

#[test]
fn talk_moves_in_syllables_and_not_as_a_steady_murmur() {
    const STEPS_PER_SECOND: f64 = 1_000.0 / 15.0;
    // Syllables open and close the mouth about four times each second.
    let moves = |kind| {
        let levels = envelope(&listen(kind, SEED, 30, 1.0), 500.0);
        let middle = mean(&levels);
        let changes: Vec<f64> = levels.iter().map(|level| level / middle - 1.0).collect();
        let at = |rate: f64| {
            let (mut sines, mut cosines) = (0.0, 0.0);
            for (index, change) in changes.iter().enumerate() {
                let (sine, cosine) = (TAU * rate * index as f64 / STEPS_PER_SECOND).sin_cos();
                sines += sine * change;
                cosines += cosine * change;
            }
            (sines * sines + cosines * cosines).sqrt() / changes.len() as f64
        };
        mean(
            &(0..60)
                .map(|step| at(2.0 + 0.1 * f64::from(step)))
                .collect::<Vec<_>>(),
        )
    };
    let (talk, air) = (
        moves(LayerKind::Conversation),
        moves(LayerKind::Ventilation),
    );
    assert!(talk > 2.0 * air, "{talk} {air}");
}

#[test]
fn sounds_of_a_quiet_room_come_as_often_as_their_usual_pause_says() {
    const TEN_MINUTES: usize = 600;
    for kind in [
        LayerKind::Tableware,
        LayerKind::Footsteps,
        LayerKind::PageTurns,
    ] {
        let usual = starts(kind, SEED, TEN_MINUTES, |_| 30.0).len();
        let rare = starts(kind, SEED, TEN_MINUTES, |_| 180.0);
        let name = kind.as_str();
        assert!((8..=30).contains(&usual), "{name}: {usual}");
        assert!((1..=6).contains(&rare.len()), "{name}: {rare:?}");
        assert!(rare[0] < 90.0, "{name}: {rare:?}");
    }
}

#[test]
fn cups_and_plates_do_not_ring() {
    // A thing that rings is still loud a fifth of a second after the knock.
    let frames = listen(LayerKind::Tableware, SEED, 240, 1.0);
    let sound: Vec<f64> = frames.iter().map(|frame| f64::from(frame[0])).collect();
    let steps: Vec<f64> = sound.chunks_exact(STEP).map(power).collect();
    let falls = clearest_drops(&sound).into_iter().map(|at| {
        let after = mean(&steps[at + 220..at + 240]);
        decibels(mean(&steps[at..at + 5])) - decibels(after)
    });
    let fall = median(falls.collect());
    assert!(fall > 20.0, "{fall} dB");
}
