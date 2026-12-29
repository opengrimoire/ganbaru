<!--
  @component
  Decides when the break screen covers the phone: during a break of its own run, or during a confirmed break that
  another device runs while this phone has no open run.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { requestRemoteFocusControl } from "$lib/api/focus-device-activity";
  import MobileBreakScreen from "$lib/components/mobile/MobileBreakScreen.svelte";
  import { breakScreenShown, breakScreenView } from "$lib/pomodoro/break-screen";
  import { followedBreak } from "$lib/pomodoro/followed-break";
  import type { FocusIntent } from "$lib/pomodoro/native-focus";
  import { remoteFocusRequest } from "$lib/pomodoro/remote-control";
  import { getFocusSession } from "$lib/stores/focus-session.svelte";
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

  const session = getFocusSession();
  /** The break of another device, which this phone shows too while it runs none itself. */
  const breakElsewhere = $derived(followedBreak(session.view, session.nowMs));

  onMount(() => session.follow());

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
      const { phase } = breakElsewhere;
      const running = breakElsewhere.kind === "running" ? breakElsewhere : null;
      const endMs = breakElsewhere.kind === "running" ? breakElsewhere.endsAtMs : breakElsewhere.endedAtMs;
      return breakScreenView({
        phase,
        mode: running ? "running" : "return_wait",
        phaseDeadlineMs: running ? endMs : null,
        runDeadlineMs: endMs,
        remainingSeconds: running ? Math.ceil((endMs - session.nowMs) / 1_000) : 0,
        overtimeSeconds: running ? 0 : Math.floor((session.nowMs - endMs) / 1_000),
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
      // The countdown ends the break and the finished screen returns from it, which is one request to the other device.
      const ends = intent.kind === "skip_break" || intent.kind === "advance";
      const request = ends ? remoteFocusRequest(breakElsewhere.activity, "skip_break") : null;
      if (!request) throw new Error("Another device runs this Focus break");
      await requestRemoteFocusControl(request);
      await session.refresh();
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
