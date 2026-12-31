//! When a dictation in another app starts, says that it hears nothing, and ends by itself.

use ganbaru_system_typing::Place;
use std::time::{Duration, Instant};

/// How long the user may be outside of every text, such as while they change windows.
const AWAY_LIMIT: Duration = Duration::from_secs(4);
/// The last words normally follow within a second.
const FINISH_LIMIT: Duration = Duration::from_secs(15);
// These match the dictation of the page, in `apps/client/src/lib/dictation/controller.ts`.
const SOUND_LEVEL: f32 = 0.004;
const SILENCE_HINT: Duration = Duration::from_secs(3);
const IDLE_LIMIT: Duration = Duration::from_secs(120);

/// Why nothing could be dictated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    NoText,
    Secret,
    Unavailable,
    NoMicrophone,
    /// The system refuses the microphone to the app.
    Denied,
    MicrophoneLost,
    Failed,
}

/// What the session does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Wait,
    /// Close the microphone and wait for the last words.
    Finish,
    End(Option<Problem>),
}

#[derive(Debug, Clone, Copy)]
enum Phase {
    /// The microphone is open, and no text has the focus yet.
    Arriving {
        since: Instant,
    },
    Listening {
        sound_at: Instant,
        words_at: Instant,
        /// When the user left the last text.
        away_since: Option<Instant>,
    },
    Finishing {
        since: Instant,
    },
}

pub struct Course {
    phase: Phase,
    arrival_limit: Duration,
}

impl Course {
    /// Starts a dictation that needs a text within `arrival_limit`.
    pub fn new(now: Instant, arrival_limit: Duration) -> Self {
        Self {
            phase: Phase::Arriving { since: now },
            arrival_limit,
        }
    }

    pub fn hear(&mut self, level: f32, now: Instant) {
        if let Phase::Listening { sound_at, .. } = &mut self.phase
            && level >= SOUND_LEVEL
        {
            *sound_at = now;
        }
    }

    pub fn recognize(&mut self, now: Instant) {
        if let Phase::Listening { words_at, .. } = &mut self.phase {
            *words_at = now;
        }
    }

    /// Ends the listening. Returns whether the microphone has to close now.
    pub fn finish(&mut self, now: Instant) -> bool {
        if self.finishing() {
            return false;
        }
        self.phase = Phase::Finishing { since: now };
        true
    }

    /// Whether no text has had the focus yet.
    pub fn arriving(&self) -> bool {
        matches!(self.phase, Phase::Arriving { .. })
    }

    pub fn finishing(&self) -> bool {
        matches!(self.phase, Phase::Finishing { .. })
    }

    /// Whether the microphone delivered nothing for a while.
    pub fn silent(&self, now: Instant) -> bool {
        matches!(self.phase, Phase::Listening { sound_at, .. } if now - sound_at >= SILENCE_HINT)
    }

    /// What to do now that `place` has the focus.
    pub fn step(&mut self, place: Place, now: Instant) -> Step {
        match &mut self.phase {
            Phase::Arriving { since } => match place {
                Place::Text => {
                    self.phase = Phase::Listening {
                        sound_at: now,
                        words_at: now,
                        away_since: None,
                    };
                    Step::Wait
                }
                Place::Secret => Step::End(Some(Problem::Secret)),
                Place::Nowhere if now - *since >= self.arrival_limit => {
                    Step::End(Some(Problem::NoText))
                }
                Place::Nowhere => Step::Wait,
            },
            Phase::Listening {
                words_at,
                away_since,
                ..
            } => {
                let away = if place == Place::Text {
                    *away_since = None;
                    false
                } else {
                    now - *away_since.get_or_insert(now) >= AWAY_LIMIT
                };
                if away || now - *words_at >= IDLE_LIMIT {
                    Step::Finish
                } else {
                    Step::Wait
                }
            }
            Phase::Finishing { since } if now - *since >= FINISH_LIMIT => Step::End(None),
            Phase::Finishing { .. } => Step::Wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARRIVAL_LIMIT: Duration = Duration::from_millis(500);

    fn after(start: Instant, seconds: f32) -> Instant {
        start + Duration::from_secs_f32(seconds)
    }

    fn listening(start: Instant) -> Course {
        let mut course = Course::new(start, ARRIVAL_LIMIT);
        assert_eq!(course.step(Place::Text, start), Step::Wait);
        course
    }

    #[test]
    fn a_dictation_needs_a_text_soon_after_the_shortcut() {
        let start = Instant::now();
        let mut course = Course::new(start, ARRIVAL_LIMIT);
        assert_eq!(course.step(Place::Nowhere, after(start, 0.2)), Step::Wait);
        assert_eq!(
            course.step(Place::Nowhere, after(start, 0.6)),
            Step::End(Some(Problem::NoText))
        );
        let mut late = Course::new(start, ARRIVAL_LIMIT);
        assert!(late.arriving());
        assert_eq!(late.step(Place::Text, after(start, 0.4)), Step::Wait);
        assert!(!late.arriving());
        assert_eq!(late.step(Place::Nowhere, after(start, 1.0)), Step::Wait);
    }

    #[test]
    fn a_password_field_is_refused_at_once() {
        let start = Instant::now();
        assert_eq!(
            Course::new(start, ARRIVAL_LIMIT).step(Place::Secret, start),
            Step::End(Some(Problem::Secret))
        );
    }

    #[test]
    fn a_change_of_windows_does_not_end_it_but_staying_away_does() {
        let start = Instant::now();
        let mut course = listening(start);
        assert_eq!(course.step(Place::Nowhere, after(start, 1.0)), Step::Wait);
        assert_eq!(course.step(Place::Text, after(start, 4.0)), Step::Wait);
        assert_eq!(course.step(Place::Nowhere, after(start, 6.0)), Step::Wait);
        assert_eq!(course.step(Place::Secret, after(start, 9.0)), Step::Wait);
        assert_eq!(
            course.step(Place::Nowhere, after(start, 10.1)),
            Step::Finish
        );
    }

    #[test]
    fn it_ends_after_a_long_time_without_words() {
        let start = Instant::now();
        let mut course = listening(start);
        course.recognize(after(start, 60.0));
        assert_eq!(course.step(Place::Text, after(start, 179.0)), Step::Wait);
        assert_eq!(course.step(Place::Text, after(start, 180.0)), Step::Finish);
    }

    #[test]
    fn a_silent_microphone_shows_until_it_delivers_sound() {
        let start = Instant::now();
        let mut course = listening(start);
        course.hear(0.001, after(start, 2.0));
        assert!(!course.silent(after(start, 2.9)));
        assert!(course.silent(after(start, 3.0)));
        course.hear(0.02, after(start, 3.5));
        assert!(!course.silent(after(start, 4.0)));
    }

    #[test]
    fn finishing_happens_once_and_does_not_wait_forever() {
        let start = Instant::now();
        let mut course = listening(start);
        assert!(course.finish(start));
        assert!(!course.finish(after(start, 1.0)));
        assert!(!course.silent(after(start, 9.0)));
        assert_eq!(course.step(Place::Nowhere, after(start, 14.0)), Step::Wait);
        assert_eq!(
            course.step(Place::Nowhere, after(start, 15.0)),
            Step::End(None)
        );
    }
}
