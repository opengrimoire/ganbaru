use super::*;

const SESSION: &str = "session-1";

fn video(id: &str) -> MediaId {
    MediaId::try_from(id.to_string()).unwrap()
}

fn selection(id: &str, position_ms: u64) -> Selection {
    Selection {
        session: SESSION.to_string(),
        media_id: video(id),
        position_ms,
        settings: Settings {
            volume: 0.5,
            muted: false,
            rate: 1.0,
        },
    }
}

/// A machine with a browser, and a fake extension that numbers its reports.
struct Bench {
    machine: TabMachine,
    now: Instant,
    generation: u64,
    sequence: u64,
    media_id: MediaId,
}

impl Bench {
    fn connected() -> Self {
        let now = Instant::now();
        let mut machine = TabMachine::new(Service::Youtube);
        assert_eq!(machine.connect(now), Output::default());
        Self {
            machine,
            now,
            generation: 0,
            sequence: 0,
            media_id: video("aaaaaaaaaaa"),
        }
    }

    fn playing() -> Self {
        let mut bench = Self::connected();
        bench.load("aaaaaaaaaaa", true);
        assert_eq!(
            statuses(&bench.state(TabStatus::Playing, 10)),
            [TabStatus::Playing]
        );
        bench
    }

    fn load(&mut self, id: &str, autoplay: bool) -> Output {
        let output = self.machine.load(selection(id, 7_000), autoplay, self.now);
        if let Some(Command::Load { generation, .. }) = output.commands.last() {
            self.generation = *generation;
            self.sequence = 0;
            self.media_id = video(id);
        }
        output
    }

    fn state(&mut self, status: TabStatus, position_ms: u64) -> Output {
        self.state_of(status, position_ms, false, None)
    }

    fn state_of(
        &mut self,
        status: TabStatus,
        position_ms: u64,
        ad: bool,
        title: Option<&str>,
    ) -> Output {
        self.sequence += 1;
        let report = Report::State {
            service: Service::Youtube,
            session: SESSION.to_string(),
            generation: self.generation,
            sequence: self.sequence,
            media_id: self.media_id.clone(),
            status,
            position_ms,
            duration_ms: Some(200_000),
            title: title.map(|title| PageText::try_from(title.to_string()).unwrap()),
            creator: None,
            image_id: None,
            ad,
        };
        self.machine.report(report, self.now)
    }

    fn attention(&mut self) -> Output {
        self.attention_for(AttentionReason::Click)
    }

    fn attention_for(&mut self, reason: AttentionReason) -> Output {
        self.machine.report(
            Report::Attention {
                service: Service::Youtube,
                session: SESSION.to_string(),
                generation: self.generation,
                reason,
            },
            self.now,
        )
    }

    fn closed(&mut self) -> Output {
        self.machine.report(
            Report::Closed {
                service: Service::Youtube,
                session: SESSION.to_string(),
                generation: self.generation,
            },
            self.now,
        )
    }

    fn resumed(&mut self) -> Output {
        self.machine.report(
            Report::Resumed {
                service: Service::Youtube,
                session: SESSION.to_string(),
                generation: self.generation,
            },
            self.now,
        )
    }

    fn wait(&mut self, duration: Duration) -> Output {
        self.now += duration;
        self.machine.tick(self.now, false)
    }

    fn command(&self, action: Action) -> Vec<Command> {
        let tab = Loaded {
            service: Service::Youtube,
            session: SESSION.to_string(),
            generation: self.generation,
            media_id: self.media_id.clone(),
            last_sequence: None,
            phase: Phase::Playing,
        };
        vec![tab.command(action)]
    }
}

fn statuses(output: &Output) -> Vec<TabStatus> {
    output
        .events
        .iter()
        .filter_map(|event| match event {
            Event::Observed(observation) => Some(observation.status),
            _ => None,
        })
        .collect()
}

#[test]
fn nothing_is_sent_without_a_browser() {
    let now = Instant::now();
    let mut machine = TabMachine::new(Service::Youtube);
    assert_eq!(machine.level(), TabLevel::Disconnected);
    assert_eq!(
        machine.load(selection("aaaaaaaaaaa", 0), true, now),
        Output::default()
    );
    assert_eq!(machine.play(now), Output::default());
    assert_eq!(machine.pause(now), Output::default());
    assert_eq!(machine.show(), Output::default());
    assert_eq!(machine.release(), Output::default());
}

#[test]
fn a_new_browser_gets_the_selection_paused_at_the_reached_position() {
    let mut bench = Bench::playing();
    bench.state(TabStatus::Playing, 42_000);
    bench.machine.disconnect();
    assert_eq!(bench.machine.level(), TabLevel::Disconnected);
    let output = bench.machine.connect(bench.now);
    assert!(matches!(
        output.commands.as_slice(),
        [Command::Load {
            generation: 2,
            position_ms: 42_000,
            autoplay: false,
            ..
        }]
    ));
    assert_eq!(bench.machine.level(), TabLevel::Connected);
}

#[test]
fn reports_of_another_selection_change_nothing() {
    let mut bench = Bench::playing();
    let (session, generation) = (SESSION.to_string(), bench.generation);
    let state = |session: &str, generation, sequence, id: &str| Report::State {
        service: Service::Youtube,
        session: session.to_string(),
        generation,
        sequence,
        media_id: video(id),
        status: TabStatus::Ended,
        position_ms: 1,
        duration_ms: None,
        title: None,
        creator: None,
        image_id: None,
        ad: false,
    };
    for report in [
        state("session-2", generation, 9, "aaaaaaaaaaa"),
        state(&session, generation + 1, 9, "aaaaaaaaaaa"),
        state(&session, generation, 9, "bbbbbbbbbbb"),
        state(&session, generation, bench.sequence, "aaaaaaaaaaa"),
        Report::Closed {
            service: Service::Youtube,
            session: session.clone(),
            generation: generation - 1,
        },
        Report::Resumed {
            service: Service::Youtube,
            session,
            generation: generation - 1,
        },
    ] {
        assert_eq!(bench.machine.report(report, bench.now), Output::default());
    }
    assert_eq!(
        statuses(&bench.state(TabStatus::Ended, 5)),
        [TabStatus::Ended]
    );
}

#[test]
fn an_ad_freezes_the_position_and_the_time_to_start() {
    let mut bench = Bench::connected();
    bench.load("aaaaaaaaaaa", true);
    bench.wait(Duration::from_secs(20));
    let output = bench.state_of(TabStatus::Playing, 3_000, true, Some("An ad"));
    assert_eq!(
        output.events,
        [Event::Observed(Observation {
            status: TabStatus::Playing,
            position_ms: 7_000,
            duration_ms: None,
            ad: true,
        })]
    );
    assert_eq!(bench.wait(Duration::from_secs(90)), Output::default());
    assert_eq!(
        bench.state_of(TabStatus::Ended, 1, true, None),
        Output::default()
    );
    bench.state(TabStatus::Loading, 7_000);
    assert_eq!(bench.wait(Duration::from_secs(4)), Output::default());
    assert_eq!(bench.machine.level(), TabLevel::Connected);
    let output = bench.wait(Duration::from_secs(1));
    assert_eq!(output.commands, bench.command(Action::Pause));
    assert_eq!(bench.machine.level(), TabLevel::Cooldown);
}

#[test]
fn a_tab_that_does_not_start_rests_and_then_works_again() {
    let mut bench = Bench::connected();
    bench.load("aaaaaaaaaaa", true);
    bench.state(TabStatus::Loading, 0);
    let output = bench.wait(START_LIMIT);
    assert_eq!(output.commands, bench.command(Action::Pause));
    assert_eq!(output.events, []);
    assert_eq!(bench.machine.level(), TabLevel::Cooldown);
    assert_eq!(bench.machine.play(bench.now), Output::default());
    bench.wait(COOLDOWN - Duration::from_secs(1));
    assert_eq!(bench.machine.level(), TabLevel::Cooldown);
    bench.wait(Duration::from_secs(1));
    assert_eq!(bench.machine.level(), TabLevel::Connected);
    assert_eq!(
        bench.machine.play(bench.now).commands,
        bench.command(Action::Play)
    );
}

#[test]
fn a_started_video_may_load_more_without_a_limit() {
    let mut bench = Bench::playing();
    bench.state(TabStatus::Loading, 1_000);
    assert_eq!(bench.wait(START_LIMIT * 2), Output::default());
    assert_eq!(bench.machine.level(), TabLevel::Connected);
}

#[test]
fn playback_that_the_app_does_not_want_is_paused_again() {
    let mut bench = Bench::playing();
    assert_eq!(
        bench.machine.pause(bench.now).commands,
        bench.command(Action::Pause)
    );
    let output = bench.state(TabStatus::Playing, 20);
    assert_eq!(output.commands, bench.command(Action::Pause));
    assert_eq!(output.events, []);
    assert_eq!(
        statuses(&bench.state(TabStatus::Paused, 30)),
        [TabStatus::Paused]
    );
    assert_eq!(bench.machine.pause(bench.now), Output::default());
}

#[test]
fn a_late_answer_to_a_pause_does_not_stop_the_next_play() {
    let mut bench = Bench::playing();
    bench.machine.pause(bench.now);
    bench.machine.play(bench.now);
    assert_eq!(bench.state(TabStatus::Paused, 20), Output::default());
    assert_eq!(
        statuses(&bench.state(TabStatus::Playing, 20)),
        [TabStatus::Playing]
    );
}

#[test]
fn the_user_pauses_resumes_and_closes_in_the_browser() {
    let mut bench = Bench::playing();
    let output = bench.state(TabStatus::Paused, 500);
    assert_eq!(output.events.get(1), Some(&Event::Paused));
    assert_eq!(output.commands, []);

    let output = bench.resumed();
    assert_eq!(output.events, [Event::Resumed]);
    assert_eq!(bench.machine.play(bench.now), Output::default());
    assert_eq!(
        statuses(&bench.state(TabStatus::Playing, 600)),
        [TabStatus::Playing]
    );

    assert_eq!(bench.closed().events, [Event::Paused]);
    assert_eq!(bench.closed().events, []);
    assert_eq!(
        bench.machine.play(bench.now).commands,
        bench.command(Action::Play)
    );
}

#[test]
fn attention_ends_when_the_wanted_video_plays() {
    let mut bench = Bench::connected();
    bench.load("aaaaaaaaaaa", true);
    assert_eq!(bench.attention(), Output::default());
    assert_eq!(bench.machine.level(), TabLevel::Attention);
    assert_eq!(bench.wait(START_LIMIT), Output::default());
    assert_eq!(bench.machine.show().commands, bench.command(Action::Show));
    let output = bench.state(TabStatus::Playing, 10);
    assert_eq!(output.commands, []);
    assert_eq!(statuses(&output), [TabStatus::Playing]);
    assert_eq!(bench.machine.level(), TabLevel::Connected);
}

#[test]
fn missing_access_has_its_own_level_until_the_extension_is_ready() {
    let mut bench = Bench::connected();
    bench.load("aaaaaaaaaaa", true);
    assert_eq!(
        bench.attention_for(AttentionReason::Access),
        Output::default()
    );
    assert_eq!(bench.machine.level(), TabLevel::AccessNeeded);
    assert_eq!(bench.wait(START_LIMIT), Output::default());
    assert_eq!(
        statuses(&bench.state(TabStatus::Loading, 0)),
        [TabStatus::Loading]
    );
    bench.state(TabStatus::Playing, 10);
    assert_eq!(bench.machine.level(), TabLevel::Connected);

    bench.load("bbbbbbbbbbb", true);
    bench.attention_for(AttentionReason::Access);
    bench.machine.pause(bench.now);
    assert_eq!(bench.machine.level(), TabLevel::AccessNeeded);
    assert_eq!(bench.state(TabStatus::Ready, 0).events, []);
    assert_eq!(bench.machine.level(), TabLevel::Connected);
}

#[test]
fn a_tab_that_recovers_after_the_session_left_is_paused() {
    for status in [TabStatus::Playing, TabStatus::Ready] {
        let mut bench = Bench::connected();
        bench.load("aaaaaaaaaaa", true);
        bench.attention();
        assert_eq!(
            bench.machine.leave(bench.now).commands,
            bench.command(Action::Pause)
        );
        assert_eq!(bench.machine.level(), TabLevel::Attention);
        let output = bench.state(status, 10);
        assert_eq!(output.commands, bench.command(Action::Pause));
        assert_eq!(output.events, []);
        assert_eq!(bench.machine.level(), TabLevel::Connected);
    }
}

#[test]
fn a_resume_after_the_session_left_is_refused() {
    let mut bench = Bench::playing();
    bench.machine.leave(bench.now);
    assert_eq!(bench.machine.leave(bench.now), Output::default());
    let output = bench.resumed();
    assert_eq!(output.commands, bench.command(Action::Pause));
    assert_eq!(output.events, []);
}

#[test]
fn an_unused_tab_is_released_and_opens_again_at_the_kept_position() {
    let mut bench = Bench::playing();
    bench.state(TabStatus::Playing, 90_000);
    bench.machine.pause(bench.now);
    assert_eq!(
        bench.wait(RELEASE_AFTER - Duration::from_secs(1)),
        Output::default()
    );
    let output = bench.wait(Duration::from_secs(1));
    assert_eq!(output.commands, bench.command(Action::Release));
    assert_eq!(bench.wait(RELEASE_AFTER), Output::default());
    assert!(matches!(
        bench.machine.play(bench.now).commands.as_slice(),
        [Command::Load {
            position_ms: 90_000,
            autoplay: true,
            ..
        }]
    ));
}

#[test]
fn an_ignored_request_for_attention_ends_as_a_pause() {
    let mut bench = Bench::connected();
    bench.load("aaaaaaaaaaa", true);
    bench.attention();
    let output = bench.wait(RELEASE_AFTER);
    assert_eq!(output.commands, bench.command(Action::Release));
    assert_eq!(output.events, [Event::Paused]);
    assert_eq!(bench.machine.level(), TabLevel::Connected);
}

#[test]
fn the_page_error_ends_the_wanted_video_only() {
    let mut bench = Bench::playing();
    assert_eq!(
        statuses(&bench.state(TabStatus::Unavailable, 0)),
        [TabStatus::Unavailable]
    );
    assert_eq!(bench.state(TabStatus::Unavailable, 0), Output::default());
}

#[test]
fn a_video_is_described_once_and_again_only_with_more_detail() {
    let mut bench = Bench::connected();
    bench.load("aaaaaaaaaaa", true);
    let described = |output: Output| {
        output
            .events
            .into_iter()
            .filter_map(|event| match event {
                Event::Described(details) => {
                    details.title.map(String::from).or(Some(String::new()))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let ad = bench.state_of(TabStatus::Playing, 1, true, Some("Ad"));
    assert!(described(ad).is_empty());
    let first = bench.state(TabStatus::Playing, 1);
    assert_eq!(described(first), [""]);
    let named = bench.state_of(TabStatus::Playing, 2, false, Some("Song"));
    assert_eq!(described(named), ["Song"]);
    let repeated = bench.state_of(TabStatus::Playing, 3, false, Some("Song (live)"));
    assert!(described(repeated).is_empty());
    bench.load("aaaaaaaaaaa", true);
    let again = bench.state_of(TabStatus::Playing, 1, false, Some("Song"));
    assert!(described(again).is_empty());
    bench.load("bbbbbbbbbbb", true);
    let other = bench.state_of(TabStatus::Playing, 1, false, Some("Other"));
    assert_eq!(described(other), ["Other"]);
}

#[test]
fn seek_and_settings_reach_the_tab_and_the_next_load() {
    let mut bench = Bench::playing();
    let settings = Settings {
        volume: 0.2,
        muted: true,
        rate: 1.5,
    };
    assert_eq!(bench.machine.seek(33_000).commands.len(), 1);
    assert_eq!(bench.machine.settings(settings).commands.len(), 1);
    bench.machine.release();
    assert_eq!(bench.machine.seek(34_000), Output::default());
    assert!(matches!(
        bench.machine.play(bench.now).commands.as_slice(),
        [Command::Load {
            position_ms: 34_000,
            volume: 0.2,
            muted: true,
            rate: 1.5,
            ..
        }]
    ));
}

#[test]
fn an_unused_tab_stays_while_the_session_plays_elsewhere() {
    let mut bench = Bench::playing();
    bench.machine.leave(bench.now);
    bench.now += RELEASE_AFTER * 3;
    assert_eq!(bench.machine.tick(bench.now, true), Output::default());
    assert_eq!(bench.wait(RELEASE_AFTER / 2), Output::default());
    assert!(matches!(
        bench.wait(RELEASE_AFTER).commands.as_slice(),
        [Command::Release { .. }]
    ));
}

#[test]
fn reports_of_the_other_service_change_nothing() {
    let mut bench = Bench::playing();
    let closed = Report::Closed {
        service: Service::Spotify,
        session: SESSION.to_string(),
        generation: bench.generation,
    };
    assert_eq!(bench.machine.report(closed, bench.now), Output::default());
    assert_eq!(bench.closed().events, [Event::Paused]);
}
