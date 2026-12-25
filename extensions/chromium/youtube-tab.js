/**
 * Plays the video that the worker asks for in the tab it manages, through the page's own media
 * element. The worker injects this file only into that tab.
 *
 * During an ad, only play, pause, volume, and mute reach the element. Position, rate, and seeks
 * wait for the video itself.
 */
(() => {
  if (globalThis.ganbaruYouTubeTab) return;
  globalThis.ganbaruYouTubeTab = true;

  const POSITION_REPORT_MS = 1000;
  const LOAD_CHECK_MS = 4000;
  const LENGTH_TOLERANCE_SECONDS = 3;
  const MEDIA_EVENTS = [
    "loadedmetadata",
    "canplay",
    "playing",
    "pause",
    "timeupdate",
    "seeked",
    "ended",
  ];
  const UNAVAILABLE_STATUSES = new Set([
    "ERROR",
    "UNPLAYABLE",
    "LIVE_STREAM_OFFLINE",
    "CONTENT_CHECK_REQUIRED",
    "AGE_CHECK_REQUIRED",
  ]);

  const port = chrome.runtime.connect({ name: "youtube-tab" });
  let video = null;
  let observer = null;
  /** @type {null | { generation: number, videoId: string, phase: "starting" | "started" | "ended", playing: boolean, seekMs: number | null, volume: number, muted: boolean, rate: number, positionMs: number, durationMs: number | null, title: string | null, channel: string | null, announcedSeconds: number | null, reportedAt: number, shown: boolean, heldAfterEnd: boolean }} */
  let target = null;

  function pageVideoId() {
    return location.pathname === "/watch" ? new URLSearchParams(location.search).get("v") : null;
  }

  function onTargetVideo() {
    return target !== null && pageVideoId() === target.videoId;
  }

  function adShowing() {
    return document.querySelector("#movie_player")?.classList.contains("ad-showing") === true;
  }

  /**
   * Whether the element holds the video itself. The length must match what the page announced, so a
   * seek never lands on an ad that the page has not marked yet.
   */
  function videoLoaded() {
    if (!video || video.readyState === 0 || adShowing() || !onTargetVideo()) return false;
    if (target.announcedSeconds === null || !Number.isFinite(video.duration)) return true;
    return Math.abs(video.duration - target.announcedSeconds) <= LENGTH_TOLERANCE_SECONDS;
  }

  /** Reads what the page itself says about its video. */
  function pagePlayer() {
    const prefix = "var ytInitialPlayerResponse = ";
    for (const script of document.scripts) {
      const text = script.textContent.trim();
      if (!text.startsWith(prefix)) continue;
      try {
        return JSON.parse(text.slice(prefix.length).replace(/;$/, ""));
      } catch {
        return null;
      }
    }
    return null;
  }

  function post(message) {
    if (!target) return;
    port.postMessage({ generation: target.generation, ...message });
  }

  function report(status) {
    if (!target) return;
    if (videoLoaded()) {
      if (target.seekMs === null) target.positionMs = Math.max(0, Math.round(video.currentTime * 1000));
      if (Number.isFinite(video.duration)) target.durationMs = Math.round(video.duration * 1000);
    }
    target.reportedAt = Date.now();
    post({
      type: "state",
      videoId: target.videoId,
      status,
      positionMs: target.positionMs,
      durationMs: target.durationMs,
      title: target.title,
      channel: target.channel,
      ad: adShowing(),
    });
  }

  function currentStatus() {
    if (video && video.readyState > 0 && !video.paused) return "playing";
    return target?.playing ? "loading" : "paused";
  }

  function applySound() {
    if (!video || !target) return;
    video.volume = target.volume;
    video.muted = target.muted;
  }

  function applyPlacement() {
    if (!target || !videoLoaded()) return;
    video.playbackRate = target.rate;
    if (target.seekMs === null) return;
    const seconds = target.seekMs / 1000;
    target.seekMs = null;
    if (Math.abs(video.currentTime - seconds) > 0.5) video.currentTime = seconds;
  }

  function startElement() {
    if (!video?.paused || !target?.playing) return;
    const { generation } = target;
    video.play().catch((error) => {
      if (target?.generation !== generation || error?.name !== "NotAllowedError") return;
      post({ type: "attention", reason: "click" });
    });
  }

  function handleMediaEvent(event) {
    if (!target || event.target !== video) return;
    if (target.phase === "ended") {
      if (event.type !== "playing") return;
      // The page starts a video of its own choice after the end. A later start is the user's.
      if (target.heldAfterEnd) {
        post({ type: "left" });
        target = null;
        return;
      }
      target.heldAfterEnd = true;
      video.pause();
      return;
    }
    if (!onTargetVideo()) return;
    switch (event.type) {
      case "loadedmetadata":
        applySound();
        applyPlacement();
        report(currentStatus());
        break;
      case "canplay":
        startElement();
        break;
      case "playing":
        if (!target.playing) {
          if (target.phase === "starting") {
            video.pause();
            return;
          }
          target.playing = true;
          post({ type: "resumed" });
        }
        target.phase = "started";
        applyPlacement();
        report("playing");
        break;
      case "pause":
        // Reaching the end and changing between ads also pause the element.
        if (video.ended || video.readyState === 0 || adShowing()) return;
        target.playing = false;
        report("paused");
        break;
      case "timeupdate":
        if (target.seekMs !== null) applyPlacement();
        if (Date.now() - target.reportedAt >= POSITION_REPORT_MS) report(currentStatus());
        break;
      case "seeked":
        report(currentStatus());
        break;
      case "ended":
        if (adShowing()) return;
        target.phase = "ended";
        target.playing = false;
        report("ended");
        break;
    }
  }

  function attach(element) {
    if (video === element) return;
    for (const type of MEDIA_EVENTS) video?.removeEventListener(type, handleMediaEvent);
    video = element;
    for (const type of MEDIA_EVENTS) video.addEventListener(type, handleMediaEvent);
    applySound();
    applyPlacement();
    if (video.readyState > 0) {
      startElement();
      report(currentStatus());
    }
  }

  /** Waits for the page to create its player, then stops watching the document. */
  function findVideo() {
    const element = document.querySelector("#movie_player video");
    if (element) {
      observer?.disconnect();
      observer = null;
      attach(element);
      return;
    }
    if (observer) return;
    observer = new MutationObserver(findVideo);
    observer.observe(document, { childList: true, subtree: true });
  }

  function readPage() {
    if (!onTargetVideo()) return;
    const player = pagePlayer();
    if (player?.videoDetails?.videoId === target.videoId) {
      target.title = player.videoDetails.title ?? null;
      target.channel = player.videoDetails.author ?? null;
      const seconds = Number(player.videoDetails.lengthSeconds);
      // A live stream announces no length.
      target.announcedSeconds = seconds > 0 ? seconds : null;
    }
    const status = player?.playabilityStatus?.status;
    if (status === "LOGIN_REQUIRED") post({ type: "sign_in" });
    else if (UNAVAILABLE_STATUSES.has(status)) report("unavailable");
  }

  /** A browser loads no media in a tab that was never on screen, and keeps loading it after that. */
  function noteVisible() {
    if (!target || target.shown || document.visibilityState !== "visible") return;
    target.shown = true;
    post({ type: "visible" });
  }

  function checkLoading(generation) {
    if (target?.generation !== generation || target.phase !== "starting" || !target.playing) return;
    if (video && video.readyState > 0) return;
    if (target.shown) startElement();
    else post({ type: "attention", reason: "hidden" });
  }

  function load(message) {
    target = {
      generation: message.generation,
      videoId: message.videoId,
      phase: "starting",
      playing: message.playing,
      seekMs: message.positionMs > 0 ? message.positionMs : null,
      volume: message.volume,
      muted: message.muted,
      rate: message.rate,
      positionMs: message.positionMs,
      durationMs: null,
      title: null,
      channel: null,
      announcedSeconds: null,
      reportedAt: 0,
      shown: message.shown,
      heldAfterEnd: false,
    };
    noteVisible();
    const ready = document.readyState !== "loading";
    if (ready) readPage();
    else document.addEventListener("DOMContentLoaded", readPage, { once: true });
    findVideo();
    setTimeout(checkLoading, LOAD_CHECK_MS, message.generation);
  }

  document.addEventListener("visibilitychange", noteVisible);

  port.onMessage.addListener((message) => {
    if (message.type === "load") {
      load(message);
      return;
    }
    if (message.type === "detach") {
      if (message.pause) video?.pause();
      target = null;
      return;
    }
    if (!target || message.generation !== target.generation) return;
    switch (message.type) {
      case "play":
        if (target.phase === "ended") return;
        target.playing = true;
        startElement();
        break;
      case "pause":
        target.playing = false;
        video?.pause();
        report("paused");
        break;
      case "seek":
        target.seekMs = message.positionMs;
        target.positionMs = message.positionMs;
        applyPlacement();
        // The element confirms a seek with its own event. One that waits for an ad has none yet.
        if (target.seekMs !== null) report(currentStatus());
        break;
      case "settings":
        target.volume = message.volume;
        target.muted = message.muted;
        target.rate = message.rate;
        applySound();
        applyPlacement();
        break;
    }
  });

  port.onDisconnect.addListener(() => {
    if (target) video?.pause();
    target = null;
    observer?.disconnect();
    document.removeEventListener("visibilitychange", noteVisible);
    globalThis.ganbaruYouTubeTab = false;
  });
})();
