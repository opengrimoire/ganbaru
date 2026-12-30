import type { FocusOtherDeviceActivity } from "$lib/pomodoro/device-activity";
import { FOCUS_VISUAL_INTERVAL_MS, focusPausedPulseAmount, type FocusTakeoverStep } from "$lib/pomodoro/native-focus";
import { focusSessionPaused, focusSessionView, type LocalFocusSession } from "$lib/pomodoro/session-view";
import { getPomodoro } from "$lib/stores/pomodoro.svelte";

const CLOCK_INTERVAL_MS = 1_000;

let pomodoro = null as ReturnType<typeof getPomodoro> | null;
let activities = $state.raw<FocusOtherDeviceActivity[]>([]);
let nowMs = $state(Date.now());
let followers = 0;
let stopFollowing: (() => void) | null = null;
let readActivities: (() => Promise<void>) | null = null;

/** The displayed second of the local run, so its faster visual clock does not rebuild the session. */
const localRemainingSeconds = $derived(pomodoro?.remainingSeconds ?? 0);
const local = $derived.by((): LocalFocusSession | null => {
  const snapshot = pomodoro?.nativeSnapshot;
  if (!pomodoro?.isActive || !snapshot) return null;
  return {
    phase: pomodoro.phase,
    mode: snapshot.mode,
    remainingSeconds: localRemainingSeconds,
    totalSeconds: pomodoro.totalSecondsForPhase,
    canExtend: pomodoro.canAddFocusTime,
  };
});
const executesHere = $derived(local !== null);
const view = $derived(focusSessionView(local, activities, nowMs));
const remotePaused = $derived(local === null && focusSessionPaused(view));
let remotePulseAmount = $state(0);

/** Moves the clock each second while the shown time of another device moves, and else once at the end of its row. */
function runClock(): void {
  let visible = $state(document.visibilityState !== "hidden");
  $effect(() => {
    const update = () => {
      visible = document.visibilityState !== "hidden";
      nowMs = Date.now();
    };
    document.addEventListener("visibilitychange", update);
    return () => document.removeEventListener("visibilitychange", update);
  });
  // The clock rests during a run of this device, so the end of that run must not judge other devices by an old time.
  // A run that this device took over also stays in the rows as read before, which no sync notice replaces.
  $effect(() => {
    if (executesHere) return;
    nowMs = Date.now();
    void readActivities?.();
  });
  $effect(() => {
    if (!visible || view.kind === "none" || view.source.kind === "local") return;
    const moves = view.mode === "running" || view.mode === "return_wait";
    const delay = moves ? CLOCK_INTERVAL_MS : Math.max(CLOCK_INTERVAL_MS, view.source.activity.expiresAtMs - nowMs);
    const timer = setInterval(() => { nowMs = Date.now(); }, delay);
    return () => clearInterval(timer);
  });
  $effect(() => {
    if (!visible || !remotePaused) return;
    const timer = setInterval(() => { remotePulseAmount = focusPausedPulseAmount(performance.now()); }, FOCUS_VISUAL_INTERVAL_MS);
    return () => clearInterval(timer);
  });
}

/** Reads again for another vault, whose devices and runs are others. */
function followVault(): void {
  let known = pomodoro?.vaultContext?.vaultGeneration;
  $effect(() => {
    const generation = pomodoro?.vaultContext?.vaultGeneration;
    if (generation === undefined || generation === known) return;
    const changed = known !== undefined;
    known = generation;
    if (changed) void readActivities?.();
  });
}

function start(): () => void {
  let stopped = false;
  let stopReading: (() => void) | undefined;
  // The Android startup bundle holds this store, so the code that reads and validates the rows loads on demand.
  import("$lib/api/focus-device-activity")
    .then(({ followFocusActivities }) => {
      if (stopped) return;
      const follower = followFocusActivities((next) => {
        nowMs = Date.now();
        activities = next;
      });
      readActivities = follower.refresh;
      stopReading = follower.stop;
    })
    .catch((error: unknown) => console.warn("Failed to follow Focus of other devices:", error));
  const stopEffects = $effect.root(() => {
    runClock();
    followVault();
  });
  return () => {
    stopped = true;
    stopReading?.();
    readActivities = null;
    stopEffects();
    activities = [];
  };
}

/** Follows the activity of other devices until the returned function is called. All followers share one subscription. */
function follow(): () => void {
  followers += 1;
  stopFollowing ??= start();
  return () => {
    followers -= 1;
    if (followers > 0) return;
    stopFollowing?.();
    stopFollowing = null;
  };
}

/** The one Focus session that this device shows, whichever device executes it. */
export function getFocusSession() {
  pomodoro = getPomodoro();
  return {
    get view() { return view; },
    /** How far the paused ring's pulse has faded, from 0 to 1. */
    get pausedPulseAmount() { return remotePaused ? remotePulseAmount : pomodoro?.pausedPulseAmount ?? 0; },
    /** Activity rows of other devices, as read last. */
    get activities() { return activities; },
    /** The clock of the shown time while another device executes the session. */
    get nowMs() { return nowMs; },
    follow,
    /** Reads the activity of other devices again. */
    async refresh(): Promise<void> { await readActivities?.(); },
    /** Continues here the run that another device left, and reads the activity again, which then omits that run. */
    async takeOver(runId: string, step: FocusTakeoverStep): Promise<void> {
      try {
        await pomodoro?.takeOver(runId, step);
      } finally {
        await readActivities?.();
      }
    },
  };
}
