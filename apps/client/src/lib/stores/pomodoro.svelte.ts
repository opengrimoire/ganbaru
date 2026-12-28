import { NativeFocusClient, reportIdleOverlayVisible, type FocusControlScope } from "$lib/api/focus";
import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
import { FOCUS_VISUAL_INTERVAL_MS, focusDisplayElapsedSeconds, focusDisplayRemainingSeconds, focusNeedsVisualClock, focusPausedPulseAmount, focusSnapshotAgeMs, mergeFocusRailSegments, type FocusIntent, type FocusProjection } from "$lib/pomodoro/native-focus";
import { DEFAULT_POMODORO_CONFIG, type PomodoroConfig } from "$lib/pomodoro/rhythm";
import type { PersistedSegment } from "$lib/calendar/types";

const FOCUS_EXTENSION_SECONDS = 180;
let projection = $state.raw<FocusProjection | null>(null);
let segments = $state.raw<PersistedSegment[]>([]);
let segmentVersion = $state(0);
let visualNow = $state(0);
let receivedAt = 0;
let presentationActive = false;
let visualTimer: ReturnType<typeof setInterval> | null = null;
let connectionError = $state<string | null>(null);

function recordFailure(error: unknown): void {
  connectionError = error instanceof Error ? error.message
    : typeof error === "object" && error !== null && "message" in error && typeof error.message === "string"
      ? error.message : "Native Focus connection failed";
  console.error("Native Focus request failed:", error);
}
function acceptProjection(next: FocusProjection): void {
  const previous = projection;
  projection = next;
  // Counters run from native observation, not receipt, so re-delivered cached snapshots never move them back.
  visualNow = performance.now();
  receivedAt = visualNow - focusSnapshotAgeMs(next.snapshot, Date.now());
  connectionError = next.error;
  if (previous?.vaultGeneration !== next.vaultGeneration) segments = [];
  const snapshot = next.snapshot;
  if (snapshot) segments = mergeFocusRailSegments(segments, snapshot);
  if (previous?.vaultGeneration !== next.vaultGeneration || previous?.snapshot?.revision !== snapshot?.revision) segmentVersion += 1;
  syncVisualClock();
}
const client = new NativeFocusClient(acceptProjection, recordFailure);
/** Tick only while counters can change, so idle sessions do not invalidate dependents several times per second. */
function syncVisualClock(): void {
  const needed = presentationActive && focusNeedsVisualClock(projection?.snapshot);
  if (needed && visualTimer === null) {
    visualNow = performance.now();
    visualTimer = setInterval(() => { visualNow = performance.now(); }, FOCUS_VISUAL_INTERVAL_MS);
  } else if (!needed && visualTimer !== null) {
    clearInterval(visualTimer);
    visualTimer = null;
  }
}
function beginPresentation(): void {
  if (presentationActive) return;
  presentationActive = true;
  visualNow = performance.now();
  syncVisualClock();
  void client.initialize().catch(recordFailure);
  // The mobile shell checks the stream through `recoverMobileRun` when the app returns to the foreground.
  if (BUILD_PLATFORM_PROFILE.shell === "desktop" && typeof document !== "undefined") {
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible") void client.resume().catch(recordFailure);
    });
  }
}
function command(intent: FocusIntent): Promise<void> { return client.command(intent); }
function dispatch(intent: FocusIntent): void { void command(intent).catch(recordFailure); }
function currentConfig(): PomodoroConfig { return projection?.snapshot?.run?.configuration ?? DEFAULT_POMODORO_CONFIG; }
function isRunning(): boolean { return projection?.snapshot?.mode === "running"; }
function isActive(): boolean {
  const snapshot = projection?.snapshot;
  return Boolean(snapshot?.run && snapshot.run.endedAtMs === null && snapshot.mode !== "stopped" && snapshot.mode !== "expired");
}
function visualElapsedMs(): number { return Math.max(0, visualNow - receivedAt); }
function remainingSeconds(): number {
  const snapshot = projection?.snapshot;
  if (!snapshot) return DEFAULT_POMODORO_CONFIG.rhythm.kind === "count" ? DEFAULT_POMODORO_CONFIG.rhythm.focusDurationMinutes * 60 : 0;
  return focusDisplayRemainingSeconds(snapshot, visualElapsedMs());
}

/** Reactive presentation of accepted native execution. Visual time never writes history. */
export function getPomodoro() {
  beginPresentation();
  return {
    /** Calendar reviews share the native vault context without supplying execution evidence. */
    get vaultContext() {
      return projection?.vaultId ? { vaultId: projection.vaultId, vaultGeneration: projection.vaultGeneration } : null;
    },
    get phase() { return projection?.snapshot?.segment?.phase ?? "focus"; },
    get remainingSeconds() { return remainingSeconds(); },
    get phaseElapsedSeconds() {
      const snapshot = projection?.snapshot;
      return snapshot ? focusDisplayElapsedSeconds(snapshot, visualElapsedMs()) : 0;
    },
    get phaseWorkDurationSeconds() { return (projection?.snapshot?.segment?.chosenDurationMs ?? 0) / 1000; },
    get currentConfig() { return currentConfig(); },
    get isRunning() { return isRunning(); },
    get isActive() { return isActive(); },
    get totalSecondsForPhase() { return (projection?.snapshot?.segment?.chosenDurationMs ?? 0) / 1000; },
    get canAddFocusTime() {
      const snapshot = projection?.snapshot;
      return isActive() && snapshot?.segment?.phase === "focus" && !snapshot.focusExtensionUsed
        && (snapshot.mode === "running" || snapshot.mode === "manual_pause");
    },
    get canPauseResume() {
      const snapshot = projection?.snapshot;
      return isActive() && snapshot?.segment?.phase === "focus" && (snapshot.mode === "running" || snapshot.mode === "manual_pause");
    },
    get pausedPulseAmount() { return projection?.snapshot?.mode === "manual_pause" ? focusPausedPulseAmount(visualNow) : 0; },
    get formattedTime() { const seconds = remainingSeconds(); return `${String(Math.floor(seconds / 60)).padStart(2, "0")}:${String(seconds % 60).padStart(2, "0")}`; },
    get activeOccurrenceId() { return isActive() ? projection?.snapshot?.run?.occurrenceId ?? null : null; },
    get activeRunId() { return isActive() ? projection?.snapshot?.run?.id ?? null : null; },
    async setAutomaticAdmissionSuppressed(suppressed: boolean) {
      const generation = projection?.vaultGeneration;
      const vaultId = projection?.vaultId;
      try { await command({ kind: "set_automatic_admission_suppressed", suppressed }); }
      catch (error) {
        if (typeof error !== "object" || error === null || !("code" in error) || error.code !== "stale_revision"
          || projection?.vaultGeneration !== generation || projection?.vaultId !== vaultId) throw error;
        await command({ kind: "set_automatic_admission_suppressed", suppressed });
      }
    },
    get breakOvertimeSeconds() {
      const snapshot = projection?.snapshot;
      return snapshot?.mode === "return_wait"
        ? Math.floor(Math.max(0, snapshot.observedAtMs - snapshot.returnStartedAtMs + visualElapsedMs()) / 1000) : 0;
    },
    get idleElapsedSeconds() {
      const snapshot = projection?.snapshot;
      return snapshot?.mode !== "idle_pause" && snapshot?.mode !== "idle_failed" ? 0
        : Math.floor(Math.max(0, snapshot.observedAtMs - snapshot.idleStartedAtMs + visualElapsedMs()) / 1000);
    },
    get segments() { return segments; },
    get segmentVersion() { return segmentVersion; },
    get suspendedAway() {
      const snapshot = projection?.snapshot;
      return snapshot?.mode === "suspended" ? { awaySeconds: Math.floor(Math.max(0, snapshot.suspendReturnedAtMs - snapshot.suspendStartedAtMs) / 1000) } : null;
    },
    async dismissSuspend(resume: boolean) { await command({ kind: "resolve_suspend", resume }); },
    get idlePaused() {
      const snapshot = projection?.snapshot;
      if (!snapshot || (snapshot.mode !== "idle_pause" && snapshot.mode !== "idle_failed")) return null;
      return {
        idleSeconds: Math.floor(Math.max(0, snapshot.idleDetectedAtMs - snapshot.idleStartedAtMs) / 1000),
        nativeOverlay: BUILD_PLATFORM_PROFILE.shell === "desktop" && projection?.error === null,
        idleStartMs: snapshot.idleStartedAtMs,
        overlayStartedAtMs: snapshot.idleDetectedAtMs,
        focusFailed: snapshot.mode === "idle_failed", focusFailedAtMs: snapshot.mode === "idle_failed" ? snapshot.focusFailedAtMs : null,
      };
    },
    async dismissIdle(resume: boolean) { await command({ kind: "resolve_idle", resume }); },
    /** The fallback warning reports visibility without starting its own failure timer. */
    async reportIdleVisibility() {
      const current = projection;
      const snapshot = current?.snapshot;
      if (!current || !snapshot?.run || !snapshot.segment || snapshot.mode !== "idle_pause") return;
      await reportIdleOverlayVisible({
        vaultGeneration: current.vaultGeneration, runId: snapshot.run.id,
        segmentId: snapshot.segment.id, idleDetectedAtMs: snapshot.idleDetectedAtMs,
      });
    },
    /** Native Calendar resolves configuration; editor drafts cannot become execution input. */
    setActiveIdleThresholdMinutes(minutes: number) { dispatch({ kind: "set_idle_timeout", minutes }); },
    async stopSession() { await command({ kind: "stop" }); },
    pause() { dispatch({ kind: "pause" }); },
    start() { dispatch({ kind: projection?.snapshot?.mode === "manual_pause" ? "resume" : "advance" }); },
    skip() { dispatch({ kind: "advance" }); },
    stop() { dispatch({ kind: "stop" }); },
    addFocusTime(seconds: number = FOCUS_EXTENSION_SECONDS) { dispatch({ kind: "extend_focus", seconds }); },
    /** Subscribe and read the startup projection once; native execution reconciles orphans on its own tick. */
    async cleanupOrphans() { await client.initialize(); },
    /** Start the presentation, or check its stream and read the projection once when the app returns. */
    async recoverMobileRun() { beginPresentation(); await client.initialize(); await client.resume(); },
    prepareForMobileBackground() { presentationActive = false; syncVisualClock(); },
    get nativeSnapshot() { return projection?.snapshot ?? null; },
    async controlOverlay(intent: FocusIntent, scope: FocusControlScope) { await client.command(intent, scope); },
    get error() { return connectionError; },
  };
}
