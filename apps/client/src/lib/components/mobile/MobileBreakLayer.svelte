<!--
  @component
  Decides when the break screen covers the phone: during a break of its own run, or during a confirmed break that
  another device runs while this phone has no open run.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { followFocusActivities, requestRemoteFocusControl } from "$lib/api/focus-device-activity";
  import MobileBreakScreen from "$lib/components/mobile/MobileBreakScreen.svelte";
  import { breakScreenShown, breakScreenView } from "$lib/pomodoro/break-screen";
  import type { FocusOtherDeviceActivity } from "$lib/pomodoro/device-activity";
  import { followedBreak } from "$lib/pomodoro/followed-break";
  import type { FocusIntent } from "$lib/pomodoro/native-focus";
  import { remoteFocusRequest } from "$lib/pomodoro/remote-control";
  import { getPomodoro } from "$lib/stores/pomodoro.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";

  let {
    shown = $bindable(false),
  }: {
    /** Whether the screen covers the shell. */
    shown?: boolean;
  } = $props();

  const pomodoro = getPomodoro();
  const preferences = getPreferences();

  /** Focus of other devices, whose confirmed breaks this phone shows too while it runs none itself. */
  let otherActivities = $state.raw<FocusOtherDeviceActivity[]>([]);
  let followedClockMs = $state(Date.now());
  let focusFollower: ReturnType<typeof followFocusActivities> | null = null;
  const runOpenHere = $derived(pomodoro.nativeSnapshot?.run != null && pomodoro.nativeSnapshot.run.endedAtMs === null);
  const breakElsewhere = $derived(runOpenHere ? null : followedBreak(otherActivities, followedClockMs));
  const followsBreak = $derived(breakElsewhere !== null);
  $effect(() => {
    if (!followsBreak) return;
    const timer = setInterval(() => { followedClockMs = Date.now(); }, 1_000);
    return () => clearInterval(timer);
  });

  onMount(() => {
    const follower = followFocusActivities((activities) => {
      followedClockMs = Date.now();
      otherActivities = activities;
    });
    focusFollower = follower;
    return () => follower.stop();
  });

  /** Whether the break screen covers the shell; it changes only with the accepted phase, never with the running time. */
  const ownBreakShown = $derived.by(() => {
    const snapshot = pomodoro.nativeSnapshot;
    return snapshot !== null && snapshot.segment !== null && breakScreenShown({ phase: snapshot.segment.phase, mode: snapshot.mode });
  });
  $effect(() => { shown = breakView !== null; });
  const breakRemainingSeconds = $derived(ownBreakShown ? pomodoro.remainingSeconds : 0);
  const breakOvertimeSeconds = $derived(ownBreakShown ? pomodoro.breakOvertimeSeconds : 0);
  const breakView = $derived.by(() => {
    if (breakElsewhere) {
      const { phase, endsAtMs } = breakElsewhere;
      return breakScreenView({
        phase,
        mode: "running",
        phaseDeadlineMs: endsAtMs,
        runDeadlineMs: endsAtMs,
        remainingSeconds: Math.ceil((endsAtMs - followedClockMs) / 1_000),
        overtimeSeconds: 0,
        breakExtensionMs: 0,
        // The other device applies its own limit, which this phone does not know.
        extensionLimitMinutes: null,
        endPresses: preferences.focusBreakEndEscPresses,
      });
    }
    const snapshot = pomodoro.nativeSnapshot;
    if (!ownBreakShown || !snapshot?.run || !snapshot.segment) return null;
    return breakScreenView({
      phase: snapshot.segment.phase,
      mode: snapshot.mode,
      phaseDeadlineMs: snapshot.phaseDeadlineMs,
      runDeadlineMs: snapshot.run.plannedEndMs,
      remainingSeconds: breakRemainingSeconds,
      overtimeSeconds: breakOvertimeSeconds,
      breakExtensionMs: snapshot.breakExtensionMs,
      extensionLimitMinutes: preferences.focusBreakExtensionLimit,
      endPresses: preferences.focusBreakEndEscPresses,
    });
  });

  /** Sends an intent bound to the break on screen, so a late tap cannot act on the phase after it. */
  async function sendBreakIntent(intent: FocusIntent): Promise<void> {
    if (breakElsewhere) {
      const request = intent.kind === "skip_break" ? remoteFocusRequest(breakElsewhere.activity, intent.kind) : null;
      if (!request) throw new Error("Another device runs this Focus break");
      await requestRemoteFocusControl(request);
      await focusFollower?.refresh();
      return;
    }
    const snapshot = pomodoro.nativeSnapshot;
    const vault = pomodoro.vaultContext;
    if (!vault || !snapshot?.run || !snapshot.segment) throw new Error("There is no Focus break to control");
    await pomodoro.controlOverlay(intent, {
      vaultGeneration: vault.vaultGeneration, runId: snapshot.run.id, segmentId: snapshot.segment.id,
    });
  }
</script>

{#if breakView}
  <MobileBreakScreen view={breakView} onIntent={sendBreakIntent} />
{/if}
