/**
 * Plays the song that the worker asks for in the tab it manages, through the controls of Spotify's
 * own player. The worker injects this file, after `spotify-dom.js`, only into that tab.
 *
 * Time comes only from the position that the page shows, so playback at another speed stays right.
 * During an ad, nothing but the user's own play and pause reaches the page.
 */
(() => {
  if (globalThis.ganbaruSpotifyTab) return;
  globalThis.ganbaruSpotifyTab = true;

  const TICK_MS = 1000;
  /** Longest time a start may take. The app gives up a little later. */
  const START_TICKS = 30;
  /** The largest step of the shown position that counts as playing and not as a jump. */
  const MAX_ADVANCE_MS = 3000;
  /** Time in which the page shows the result of a click or a seek. */
  const SETTLE_MS = 2000;
  const SEEK_TOLERANCE_MS = 2500;
  /** Spotify starts a song of its own after the end, so the end counts a little earlier. */
  const END_LEAD_MS = 2500;
  /** A song that changes with no more than this left also reached its end. */
  const END_MARGIN_MS = 15_000;
  /** Time for the app to send the next song before the old one is paused. */
  const END_GRACE_MS = 1200;
  const NUDGE_AFTER_MS = 3500;
  const HIDDEN_AFTER_MS = 5000;
  const CLICK_AFTER_MS = 10_000;
  const SIGNED_OUT_AFTER_MS = 3000;
  const UNPLAYABLE_AFTER_MS = 5000;
  const MISSING_AFTER_MS = 12_000;
  const OTHER_SONG_AFTER_MS = 10_000;
  const VOLUME_TOLERANCE = 0.1;

  const page = globalThis.ganbaruSpotify;
  const port = chrome.runtime.connect({ name: "spotify-tab" });

  /**
   * The current request. `key` names its song in the player bar once the page has it, and `before`
   * is what the bar held when the request came.
   * @type {null | { generation: number, mediaId: string, phase: "starting" | "started" | "ended", playing: boolean, seekMs: number | null, volume: number, played: boolean, key: string | null, before: { key: string, positionMs: number } | null, startedAt: number, waitingSince: number, conditions: Map<string, number>, asked: boolean, nudged: boolean, positionMs: number, durationMs: number | null, title: string | null, creator: string | null, imageId: string | null, volumeSet: boolean, held: boolean }}
   */
  let target = null;
  /** Label of the play button while music plays. It is learned, since the page translates it. */
  let playingLabel = null;
  let otherLabelSeen = null;
  /** @type {null | { key: string, positionMs: number, label: string | null }} */
  let sample = null;
  let movedAt = Number.NEGATIVE_INFINITY;
  /** The last click of this script, and when the page must show its result. */
  let click = { playing: false, settledAt: 0 };
  let seekUntil = 0;
  /** @type {null | { user: number, ours: number }} */
  let volume = null;
  let openedId = null;
  let lastReport = "";
  let observed = null;

  const observer = new MutationObserver(tick);
  const interval = setInterval(tick, TICK_MS);

  function pageTrackId() {
    return location.pathname.match(/\/track\/([A-Za-z0-9]{22})\/?$/)?.[1] ?? null;
  }

  function post(message) {
    if (target) port.postMessage({ generation: target.generation, ...message });
  }

  function report(status, ad = false) {
    if (!target) return;
    const state = {
      type: "state",
      mediaId: target.mediaId,
      status,
      positionMs: target.positionMs,
      durationMs: target.durationMs,
      title: target.title,
      creator: target.creator,
      imageId: target.imageId,
      ad,
    };
    const text = JSON.stringify(state);
    if (text === lastReport) return;
    lastReport = text;
    post(state);
  }

  /** Follows the position of the bar, and learns from it which label means playing. */
  function observeMotion(current, now) {
    const previous = sample;
    sample = current && current.positionMs !== null
      ? { key: current.key, positionMs: current.positionMs, label: current.label }
      : null;
    if (!sample || previous?.key !== sample.key) return;
    const step = sample.positionMs - previous.positionMs;
    if (step <= 0 || step > MAX_ADVANCE_MS || now < seekUntil) return;
    movedAt = now;
    if (now < click.settledAt || sample.label !== previous.label || sample.label === playingLabel) {
      otherLabelSeen = null;
      return;
    }
    // Once learned, only a second sighting in a row replaces the label.
    if (playingLabel === null || otherLabelSeen === sample.label) {
      playingLabel = sample.label;
      otherLabelSeen = null;
    } else {
      otherLabelSeen = sample.label;
    }
  }

  function isPlaying(current) {
    const now = Date.now();
    if (now < click.settledAt) return click.playing;
    if (playingLabel !== null) return current.label === playingLabel;
    return movedAt >= click.settledAt && now - movedAt <= MAX_ADVANCE_MS;
  }

  function clicked(playing) {
    click = { playing, settledAt: Date.now() + SETTLE_MS };
  }

  function setPlaying(current, playing) {
    if (isPlaying(current) === playing) return;
    clicked(playing);
    page.togglePlayback();
  }

  function applyVolume() {
    const now = page.volume();
    if (!target || now === null) return;
    target.volumeSet = true;
    volume = { user: volume?.user ?? now, ours: target.volume };
    if (Math.abs(now - target.volume) > 0.005) page.setVolume(target.volume);
  }

  /** Gives the user's own Spotify volume back, unless they changed it in the page meanwhile. */
  function restoreVolume() {
    const now = page.volume();
    if (volume && now !== null && Math.abs(now - volume.ours) <= VOLUME_TOLERANCE) page.setVolume(volume.user);
    volume = null;
  }

  function seek(positionMs) {
    target.positionMs = positionMs;
    if (page.seek(positionMs)) {
      target.seekMs = null;
      seekUntil = Date.now() + SETTLE_MS;
    } else {
      target.seekMs = positionMs;
    }
  }

  function readBar(current) {
    target.title = current.title;
    target.creator = current.creator;
    target.imageId = current.imageId;
    target.durationMs = current.durationMs ?? target.durationMs;
    if (current.positionMs === null || target.seekMs !== null) return;
    const seekDone = Date.now() >= seekUntil
      || Math.abs(current.positionMs - target.positionMs) <= SEEK_TOLERANCE_MS;
    if (seekDone) target.positionMs = current.positionMs;
  }

  /** Whether something has been true without a break for the given time. */
  function lasts(name, holds, forMs, now) {
    if (!holds) {
      target.conditions.delete(name);
      return false;
    }
    if (!target.conditions.has(name)) target.conditions.set(name, now);
    return now - target.conditions.get(name) >= forMs;
  }

  /** Whether the bar holds the requested song, and not still the one before it. */
  function holdsTarget(current) {
    if (target.key !== null) return current.key === target.key;
    if (pageTrackId() !== target.mediaId || !page.sameSong(current, page.trackPage())) return false;
    if (target.before?.key !== current.key) return true;
    return current.positionMs !== null && current.positionMs < Math.max(target.before.positionMs, TICK_MS);
  }

  function giveUp() {
    report("unavailable");
    target = null;
  }

  function ask(reason) {
    if (target.asked) return;
    target.asked = true;
    post({ type: "attention", reason });
  }

  function tickStarting(current, now) {
    if (openedId !== target.mediaId && page.ready()) openTarget();
    const moving = current !== null && movedAt >= target.startedAt && now - movedAt <= MAX_ADVANCE_MS;
    if (current && holdsTarget(current)) {
      target.key = current.key;
      readBar(current);
      if (moving && sample !== null && now >= seekUntil) {
        begin(current);
        return;
      }
    } else if (current && moving && current.key !== target.before?.key) {
      if (!current.song) {
        // An ad comes first. The song gets its full time to start after it.
        target.waitingSince = now;
        target.conditions.clear();
        report("loading", true);
        return;
      }
      if (lasts("other", true, OTHER_SONG_AFTER_MS, now)) {
        setPlaying(current, false);
        giveUp();
        return;
      }
    }
    report(target.playing ? "loading" : "paused");
    checkStart(current, now);
  }

  /** Finds out why a song does not start, and tells the app what the user can do about it. */
  function checkStart(current, now) {
    if (!target.playing) {
      target.waitingSince = now;
      return;
    }
    const waited = now - target.waitingSince;
    const trackPage = pageTrackId() === target.mediaId ? page.trackPage() : null;
    if (lasts("signedOut", page.signedOut(), SIGNED_OUT_AFTER_MS, now)) {
      ask("click");
      return;
    }
    if (
      lasts("missing", trackPage === null, MISSING_AFTER_MS, now)
      || lasts("unplayable", trackPage !== null && !trackPage.playable, UNPLAYABLE_AFTER_MS, now)
    ) {
      giveUp();
      return;
    }
    if (waited >= NUDGE_AFTER_MS && !target.nudged && playingLabel !== null && trackPage?.playable) {
      target.nudged = true;
      if (target.key !== null && current) setPlaying(current, true);
      else if (trackPage.label !== playingLabel) startTrackPage();
    }
    if (!target.played && document.visibilityState === "hidden") {
      if (waited >= HIDDEN_AFTER_MS) ask("hidden");
    } else if (waited >= CLICK_AFTER_MS) {
      ask("click");
    }
  }

  function begin(current) {
    target.phase = "started";
    if (target.seekMs !== null) seek(target.seekMs);
    if (!target.playing) {
      setPlaying(current, false);
      report("paused");
      return;
    }
    report("playing");
  }

  function tickStarted(current, now) {
    if (!current) return;
    const ours = current.key === target.key;
    if (!ours && current.song) {
      const left = target.durationMs === null ? 0 : target.durationMs - target.positionMs;
      if (left <= END_MARGIN_MS && target.playing) end();
      else leave();
      return;
    }
    if (ours) {
      readBar(current);
      if (target.seekMs !== null) seek(target.seekMs);
    }
    if (now >= click.settledAt && playingLabel !== null && isPlaying(current) !== target.playing) {
      target.playing = !target.playing;
      if (target.playing) post({ type: "resumed" });
    }
    const atEnd = ours && target.playing && now >= seekUntil && target.durationMs !== null
      && target.durationMs - target.positionMs <= END_LEAD_MS;
    if (atEnd) end();
    else report(target.playing ? "playing" : "paused", !ours);
  }

  function end() {
    target.phase = "ended";
    target.playing = false;
    report("ended");
    const { generation } = target;
    setTimeout(() => {
      if (target?.generation !== generation || target.phase !== "ended") return;
      target.held = true;
      const current = page.bar();
      if (current) setPlaying(current, false);
    }, END_GRACE_MS);
  }

  function tickEnded(current, now) {
    // Only the user starts something after the end was paused.
    if (target.held && current && now >= click.settledAt && isPlaying(current)) leave();
  }

  /** Leaves the page to the user, who chose something else in it. */
  function leave() {
    restoreVolume();
    post({ type: "left" });
    target = null;
  }

  function tick() {
    const bar = page.barElement();
    if (bar !== observed) {
      observer.disconnect();
      observed = bar;
      if (bar) {
        observer.observe(bar, {
          childList: true,
          characterData: true,
          subtree: true,
          attributes: true,
          attributeFilter: ["aria-label", "href"],
        });
      }
    }
    const now = Date.now();
    const current = page.bar();
    observeMotion(current, now);
    if (!target) return;
    if (!target.volumeSet) applyVolume();
    if (target.phase === "starting") tickStarting(current, now);
    else if (target.phase === "started") tickStarted(current, now);
    else tickEnded(current, now);
  }

  function startTrackPage() {
    clicked(true);
    page.startTrackPage();
  }

  /** Opens the song page, which starts its song by itself. */
  function openTarget() {
    const again = openedId === target.mediaId;
    openedId = target.mediaId;
    if (pageTrackId() !== target.mediaId) page.openTrack(target.mediaId);
    else if (again) startTrackPage();
  }

  function load(message) {
    const now = Date.now();
    const current = page.bar();
    const replay = openedId === message.mediaId
      && current !== null
      && pageTrackId() === message.mediaId
      && page.sameSong(current, page.trackPage());
    lastReport = "";
    seekUntil = 0;
    target = {
      generation: message.generation,
      mediaId: message.mediaId,
      phase: "starting",
      playing: message.playing,
      seekMs: message.positionMs > 0 ? message.positionMs : null,
      volume: message.muted ? 0 : message.volume,
      played: message.played,
      key: replay ? current.key : null,
      before: current && { key: current.key, positionMs: current.positionMs ?? 0 },
      startedAt: now,
      waitingSince: now,
      conditions: new Map(),
      asked: false,
      nudged: false,
      positionMs: message.positionMs,
      durationMs: null,
      title: null,
      creator: null,
      imageId: null,
      volumeSet: false,
      held: false,
    };
    applyVolume();
    if (replay) {
      seek(message.positionMs);
      if (target.playing) setPlaying(current, true);
    } else if (page.ready()) {
      openTarget();
    }
    watchStart();
    tick();
  }

  /**
   * Checks the start every second. A browser slows down repeated timers of a silent hidden page to
   * one a minute, but not timers that were all set at once.
   */
  function watchStart() {
    for (let count = 1; count <= START_TICKS; count += 1) setTimeout(tick, count * TICK_MS);
  }

  /** Plays or pauses for the user. The song before the requested one is left alone. */
  function follow(playing) {
    target.playing = playing;
    const current = page.bar();
    const ownItem = current !== null && (current.key === target.key || !current.song);
    if (ownItem) setPlaying(current, playing);
    if (playing && target.phase === "starting") {
      target.waitingSince = Date.now();
      watchStart();
    }
    if (!playing) report("paused", ownItem && !current.song);
  }

  port.onMessage.addListener((message) => {
    if (message.type === "load") {
      load(message);
      return;
    }
    if (message.type === "detach") {
      const current = page.bar();
      if (message.pause && target && current) setPlaying(current, false);
      restoreVolume();
      target = null;
      return;
    }
    if (!target || message.generation !== target.generation) return;
    switch (message.type) {
      case "play":
      case "pause":
        if (target.phase !== "ended") follow(message.type === "play");
        break;
      case "seek":
        if (target.phase === "started" && page.bar()?.key === target.key) seek(message.positionMs);
        else {
          target.seekMs = message.positionMs;
          target.positionMs = message.positionMs;
        }
        if (target.phase === "started") report(target.playing ? "playing" : "paused");
        break;
      case "settings":
        target.volume = message.muted ? 0 : message.volume;
        applyVolume();
        break;
    }
  });

  port.onDisconnect.addListener(() => {
    const current = page.bar();
    if (target && current) setPlaying(current, false);
    restoreVolume();
    target = null;
    observer.disconnect();
    clearInterval(interval);
    globalThis.ganbaruSpotifyTab = false;
  });
})();
