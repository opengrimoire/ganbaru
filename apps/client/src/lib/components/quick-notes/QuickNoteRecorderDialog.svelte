<!--
  @component
  Records one voice recording for a note: a title that names the microphone and opens a picker of the others, a large
  microphone that pulses with the voice and saves when pressed, a hint when no sound arrives, the elapsed time, and
  Cancel. Recording starts as the dialog opens with the microphone chosen last on this device, starts over when the
  user picks another, and stops by itself at the limits a note accepts.
-->
<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Mic from "@lucide/svelte/icons/mic";
  import MicOff from "@lucide/svelte/icons/mic-off";
  import { onMount, tick } from "svelte";
  import { importQuickNoteRecording } from "$lib/api/quick-notes";
  import { createNativeVoiceCaptureBackend } from "$lib/api/voice-capture";
  import Select from "$lib/components/ui/Select.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { formatPlaybackTime } from "$lib/music/playback";
  import { BUILD_PLATFORM } from "$lib/platform";
  import type { QuickNoteRecording } from "$lib/quick-notes/types";
  import { QUICK_NOTE_RECORDING_MAX_DURATION_MS } from "$lib/quick-notes/types";
  import { readPreferredVoiceInput, writePreferredVoiceInput } from "$lib/quick-notes/voice-input-preference";
  import {
    createVoiceRecorder,
    type VoiceCaptureBackend,
    type VoiceInput,
    type VoiceRecorder,
    type VoiceRecorderFailure,
    type VoiceRecorderPhase,
  } from "$lib/quick-notes/voice-recorder";
  import {
    browserVoiceCaptureSupport,
    createBrowserMediaRecorder,
    createWebVoiceCaptureBackend,
    meterBrowserStreamLevel,
  } from "$lib/quick-notes/web-voice-capture";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { portal } from "$lib/utils/portal";

  let {
    mobileLayout = false,
    onDone,
  }: {
    mobileLayout?: boolean;
    /** Receives the saved recording, or null when the user cancelled or closed after a failure. */
    onDone: (recording: QuickNoteRecording | null) => void;
  } = $props();

  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();

  /**
   * WebKitGTK's media recorder writes empty files with the GStreamer of common distributions, so the Linux app
   * records natively; other platforms record in the webview.
   */
  const backend: VoiceCaptureBackend = BUILD_PLATFORM === "linux"
    ? createNativeVoiceCaptureBackend()
    : createWebVoiceCaptureBackend({
      ...browserVoiceCaptureSupport(),
      createRecorder: createBrowserMediaRecorder,
      meterLevel: meterBrowserStreamLevel,
      importRecording: importQuickNoteRecording,
    });

  let phase = $state.raw<VoiceRecorderPhase>({ kind: "idle" });
  let recorder: VoiceRecorder | null = null;
  let element = $state<HTMLDivElement | null>(null);
  let micButton = $state<HTMLButtonElement | null>(null);
  /** Loudness of the voice between 0 and 1, which scales the ring around the microphone. */
  let level = $state(0);
  let finished = false;
  /** The microphones to offer; the webview names them only after the user allows the microphone once. */
  let inputs = $state.raw<readonly VoiceInput[]>([]);
  /** The microphone the user chose on this device, or null for the default one. */
  let preferredInputId = $state<string | null>(readPreferredVoiceInput());
  /** The microphone the latest capture recorded, kept while it saves and after a failure. */
  let recordedInput = $state.raw<VoiceInput | null>(null);

  const recording = $derived(phase.kind === "recording");
  const elapsedMs = $derived(phase.kind === "recording" ? phase.elapsedMs : phase.kind === "saving" ? phase.durationMs : 0);
  const silent = $derived(phase.kind === "recording" && phase.silent);
  const selectedInputId = $derived(
    phase.kind === "starting"
      ? phase.inputId ?? defaultInputId()
      : recordedInput?.id ?? preferredInputId ?? defaultInputId(),
  );
  const inputOptions = $derived.by(() => {
    const listed = inputs.filter((input) => input.label !== "");
    const options = listed.map((input) => ({ value: input.id, label: input.label }));
    if (recordedInput !== null && !listed.some((input) => input.id === recordedInput?.id)) {
      options.unshift({ value: recordedInput.id, label: recordedInput.label });
    }
    return options;
  });
  const microphoneLabel = $derived(
    inputOptions.find((option) => option.value === selectedInputId)?.label
      ?? t("quickNotes.recordings.defaultMicrophone"),
  );

  function defaultInputId(): string {
    return (inputs.find((input) => input.isDefault) ?? inputs[0])?.id ?? "";
  }

  async function refreshInputs(): Promise<void> {
    try {
      inputs = await backend.listInputs();
    } catch {
      // The picker keeps the microphones it listed before; recording itself reports a missing microphone.
    }
  }

  function chooseInput(inputId: string): void {
    if (inputId === selectedInputId && phase.kind === "recording") return;
    preferredInputId = inputId;
    writePreferredVoiceInput(inputId);
    recordedInput = null;
    void recorder?.switchInput(inputId);
  }

  function failureMessage(failure: VoiceRecorderFailure): string {
    if (failure === "unavailable") return t("quickNotes.recordings.reason.unavailable");
    if (failure === "denied") return t("quickNotes.recordings.reason.denied");
    if (failure === "no_microphone") return t("quickNotes.recordings.reason.noMicrophone");
    if (failure === "empty") return t("quickNotes.recordings.reason.empty");
    if (failure === "too_large") return t("quickNotes.recordings.reason.tooLarge");
    return t("quickNotes.recordings.reason.failed");
  }

  function finish(result: QuickNoteRecording | null): void {
    if (finished) return;
    finished = true;
    onDone(result);
  }

  function handlePhase(next: VoiceRecorderPhase): void {
    const started = next.kind === "recording" && phase.kind !== "recording";
    phase = next;
    if (next.kind !== "recording") level = 0;
    if (next.kind === "recording" && next.input !== null) recordedInput = next.input;
    // The webview names its microphones once the user allows one, so the list refreshes as recording starts.
    if (started) void refreshInputs();
    if (next.kind === "saved") finish(next.recording);
    else if (next.kind === "cancelled") finish(null);
  }

  function handleLevel(rms: number): void {
    // Speech sits far below full scale, so the ring answers to quiet voices too; it eases down more slowly than up.
    const target = Math.min(1, rms * 6);
    level = target > level ? target : level * 0.85 + target * 0.15;
  }

  function begin(): void {
    recorder = createVoiceRecorder({
      backend,
      now: () => performance.now(),
      setInterval: (callback, delayMs) => setInterval(callback, delayMs),
      clearInterval: (handle) => clearInterval(handle),
    }, handlePhase, handleLevel);
    void refreshInputs();
    void recorder.start(preferredInputId);
  }

  function cancel(): void {
    if (phase.kind === "starting" || phase.kind === "recording") recorder?.cancel();
    else if (phase.kind === "failed" || phase.kind === "idle") finish(null);
  }

  function retry(): void {
    if (phase.kind !== "failed") return;
    void recorder?.start(preferredInputId);
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && element) {
      trapModalTabKey(element, event);
      event.stopPropagation();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancel();
      return;
    }
    // Keys stay with the recorder, so editor shortcuts do not run behind it.
    event.stopPropagation();
  }

  onMount(() => {
    const deactivateMobileBack = mobileBackStack.activate({ handle: cancel });
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (element) deactivateFocus = activateModalFocus(element, micButton);
    });
    begin();
    return () => {
      deactivateMobileBack();
      deactivateKeyboard();
      deactivateFocus();
      // Closing the dialog while it records drops the audio and releases the microphone; a save still running is
      // ignored, and the vault collects its unreferenced file.
      finished = true;
      recorder?.cancel();
    };
  });
</script>

<div
  use:portal
  class="fixed z-90 flex items-center justify-center"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
  data-app-shortcuts="ignore"
  data-floating-root
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={element}
    class={["surface-dialog relative z-10 flex max-h-full w-full flex-col items-center overflow-y-auto text-center outline-none", mobileLayout ? "max-w-md px-5 pt-8 pb-4" : "max-w-sm px-6 pt-7 pb-4"]}
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-label={t("quickNotes.recordings.title")}
    tabindex="-1"
    onkeydown={handleKeydown}
  >
    <h2 class="max-w-full text-base font-semibold wrap-break-word">
      {t("quickNotes.recordings.titleWith")}<br />
      <Select
        inline
        appearance="text"
        value={selectedInputId}
        options={inputOptions}
        triggerLabel={microphoneLabel}
        ariaLabel={t("quickNotes.recordings.chooseMicrophone", microphoneLabel)}
        disabled={phase.kind === "saving"}
        onOpen={() => void refreshInputs()}
        onChange={chooseInput}
      />
    </h2>
    <div class="relative my-7 grid size-36 place-items-center">
      <span
        class="quick-note-recorder-ring absolute inset-0 rounded-full bg-primary/15"
        class:quick-note-recorder-ring-idle={!recording}
        style:--recorder-level={level}
        aria-hidden="true"
      ></span>
      <button
        bind:this={micButton}
        type="button"
        class="relative grid size-28 place-items-center rounded-full bg-primary text-primary-foreground transition-opacity focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-ring disabled:opacity-60"
        aria-label={recording ? t("quickNotes.recordings.stop") : t("quickNotes.recordings.title")}
        disabled={phase.kind !== "recording" && phase.kind !== "failed"}
        onclick={() => { if (phase.kind === "recording") recorder?.finish(); else retry(); }}
      >
        {#if phase.kind === "saving" || phase.kind === "starting" || phase.kind === "idle"}
          <LoaderCircle class="size-10 animate-spin motion-reduce:animate-none" strokeWidth={1.5} aria-hidden="true" />
        {:else if phase.kind === "failed"}
          <MicOff class="size-11" strokeWidth={1.5} aria-hidden="true" />
        {:else}
          <Mic class="size-11" strokeWidth={1.5} aria-hidden="true" />
        {/if}
      </button>
    </div>
    <div class="flex min-h-16 flex-col items-center gap-1" aria-live="polite">
      {#if phase.kind === "failed"}
        <p class="text-sm" role="alert">{failureMessage(phase.failure)}</p>
      {:else if phase.kind === "saving"}
        <p class="text-lg">{t("quickNotes.recordings.saving")}</p>
      {:else if phase.kind === "recording"}
        <p class="text-lg">{t("quickNotes.recordings.listening")}</p>
        {#if silent}
          <p class="text-xs text-destructive" role="status">{t("quickNotes.recordings.noSound")}</p>
        {:else}
          <p class="text-xs text-muted-foreground">{t("quickNotes.recordings.stopHint")}</p>
        {/if}
      {:else}
        <p class="text-lg">{t("quickNotes.recordings.starting")}</p>
      {/if}
    </div>
    <p class="mt-2 text-sm text-muted-foreground tabular-nums" aria-hidden={phase.kind !== "recording" && phase.kind !== "saving"}>
      {formatPlaybackTime(elapsedMs)} / {formatPlaybackTime(QUICK_NOTE_RECORDING_MAX_DURATION_MS)}
    </p>
    <div class="mt-4 flex w-full justify-end gap-2">
      {#if phase.kind === "failed"}
        <button type="button" class="h-9 rounded-lg px-3 text-sm hover:bg-accent pointer-coarse:h-11" onclick={retry}>{t("common.retry")}</button>
        <button type="button" class="h-9 rounded-lg px-3 text-sm hover:bg-accent pointer-coarse:h-11" onclick={cancel}>{t("common.close")}</button>
      {:else}
        <button type="button" class="h-9 rounded-lg px-3 text-sm hover:bg-accent disabled:opacity-40 pointer-coarse:h-11" disabled={phase.kind === "saving"} onclick={cancel}>{t("common.cancel")}</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .quick-note-recorder-ring {
    transform: scale(calc(0.82 + var(--recorder-level, 0) * 0.18));
    transition: transform 80ms linear;
  }

  .quick-note-recorder-ring-idle {
    transform: scale(0.82);
  }

  @media (prefers-reduced-motion: reduce) {
    .quick-note-recorder-ring {
      transform: none;
      transition: none;
    }
  }
</style>
