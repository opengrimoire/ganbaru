<script lang="ts">
  import Mic from "@lucide/svelte/icons/mic";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatPlaybackTime } from "$lib/music/playback";
  import { QUICK_NOTE_RECORDING_MAX_DURATION_MS } from "$lib/quick-notes/types";
  import { cn } from "$lib/utils";

  /**
   * The welcome scene's voice recorder, drawn as the recorder dialog draws itself over a backdrop: listening on the
   * default microphone, its ring following the voice's `level`, and its time counting `recordedMs` up to the longest a
   * recording may last. The microphone button, which stops it, is named for the pointer or finger.
   */
  let { opacity, recordedMs, level, mobile, hovered }: {
    opacity: number;
    recordedMs: number;
    level: number;
    mobile: boolean;
    /** Whether the part of that name is under the desktop pointer. */
    hovered: (name: string) => boolean;
  } = $props();

  const { t } = getLocalization();
  const QUIET_SCALE = 0.82;
</script>

<div data-scene-cover class="absolute inset-0 z-40 flex items-center justify-center p-4" style:opacity={opacity < 1 ? opacity : undefined}>
  <div class="surface-backdrop absolute inset-0"></div>
  <div class={cn("surface-dialog relative z-10 flex w-full flex-col items-center text-center", mobile ? "max-w-md px-5 pt-8 pb-4" : "max-w-sm px-6 pt-7 pb-4")}>
    <h2 class="max-w-full text-base font-semibold wrap-break-word">
      {t("quickNotes.recordings.titleWith")}<br />{t("quickNotes.recordings.defaultMicrophone")}
    </h2>
    <div class="relative my-7 grid size-36 place-items-center">
      <span class="absolute inset-0 rounded-full bg-primary/15" style:transform={`scale(${QUIET_SCALE + level * (1 - QUIET_SCALE)})`}></span>
      <span data-cursor="quick-notes-recorder-stop" class="relative grid size-28 place-items-center rounded-full bg-primary text-primary-foreground">
        <Mic class="size-11" strokeWidth={1.5} />
      </span>
    </div>
    <div class="flex min-h-16 flex-col items-center gap-1">
      <p class="text-lg">{t("quickNotes.recordings.listening")}</p>
      <p class="text-xs text-muted-foreground">{t("quickNotes.recordings.stopHint")}</p>
    </div>
    <p class="mt-2 text-sm text-muted-foreground tabular-nums">{formatPlaybackTime(recordedMs)} / {formatPlaybackTime(QUICK_NOTE_RECORDING_MAX_DURATION_MS)}</p>
    <div class="mt-4 flex w-full justify-end gap-2">
      <span data-scene-hover="recorder:cancel" class={cn("flex items-center rounded-lg px-3 text-sm", mobile ? "h-11" : "h-9", hovered("recorder:cancel") && "bg-accent")}>{t("common.cancel")}</span>
    </div>
  </div>
</div>
