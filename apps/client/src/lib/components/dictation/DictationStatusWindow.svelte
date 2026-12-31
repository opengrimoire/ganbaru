<!--
  @component
  The small window beside the taskbar that shows a dictation in another app. It takes no focus and no clicks, so it only
  shows: the words that can still change, which Windows cannot show inside the other app, and what the microphone does.
-->
<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Mic from "@lucide/svelte/icons/mic";
  import MicOff from "@lucide/svelte/icons/mic-off";
  import { onMount } from "svelte";
  import { onDictationStatus, type DictationStatus } from "$lib/api/dictation-shortcut";
  import { easedVoiceLevel } from "$lib/dictation/voice-level";
  import VoiceWave from "./VoiceWave.svelte";

  let status = $state.raw<DictationStatus | null>(null);
  let level = $state(0);

  onMount(() => {
    const listening = onDictationStatus((next) => {
      status = next;
      level = easedVoiceLevel(level, next.level);
    });
    listening.catch((error: unknown) => console.error("the dictation status is not heard", error));
    return () => void listening.then((stop) => stop(), () => undefined);
  });
</script>

<div class="flex h-dvh items-center gap-3 overflow-hidden bg-popover px-4 text-popover-foreground" role="status">
  {#if status !== null}
    <span class="relative grid size-8 shrink-0 place-items-center rounded-full bg-primary/12 text-primary">
      <VoiceWave {level} />
      {#if status.listening === "finishing"}
        <LoaderCircle size={16} strokeWidth={2} class="relative animate-spin motion-reduce:animate-none" aria-hidden="true" />
      {:else if status.listening === "silent"}
        <MicOff size={16} strokeWidth={2} class="relative" aria-hidden="true" />
      {:else}
        <Mic size={16} strokeWidth={2} class="relative" aria-hidden="true" />
      {/if}
    </span>
    <div class="min-w-0 flex-1">
      {#if status.pending !== ""}
        <!-- The newest words stand at the end, so a long line loses its start. -->
        <p class="flex justify-end overflow-hidden text-sm whitespace-nowrap">
          <span class="min-w-full shrink-0"><bdi>{status.pending}</bdi></span>
        </p>
      {/if}
      <p class="truncate text-xs text-muted-foreground">{status.text}</p>
    </div>
  {/if}
</div>
