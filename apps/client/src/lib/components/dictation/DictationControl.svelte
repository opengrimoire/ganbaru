<!--
  @component
  Starts dictation into the texts of one place. While it listens, the microphone button becomes a small pill with the
  loudness of the voice, the language, and a stop button. The text keeps the focus, so the words land at its caret.
-->
<script lang="ts">
  import Mic from "@lucide/svelte/icons/mic";
  import { onMount } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDictation } from "$lib/stores/dictation.svelte";
  import DictationPill from "./DictationPill.svelte";

  let {
    place,
    buttonClass,
    iconSize = 16,
    iconStrokeWidth = 2,
    disabled = false,
    disabledReason,
    chooseText,
    pillElsewhere = false,
  }: {
    /** The element whose texts take the words. */
    place: HTMLElement | null | undefined;
    /** Classes that make the microphone look like the buttons beside it. */
    buttonClass: string;
    iconSize?: number;
    iconStrokeWidth?: number;
    disabled?: boolean;
    disabledReason?: string;
    /** Picks or makes the text a new dictation writes in. Without one, it is the text of `place` the user was in last. */
    chooseText?: () => Promise<HTMLElement | null>;
    /** Whether the owner shows the pill in another spot. The microphone then stays, and stops the dictation too. */
    pillElsewhere?: boolean;
  } = $props();

  const { t } = getLocalization();
  const dictation = getDictation();

  const running = $derived(place != null && dictation.hearsAt(place));
  const label = $derived(running ? t("dictation.stop") : t("dictation.start"));

  onMount(() => dictation.follow());

  $effect(() => {
    const current = place;
    if (current == null) return;
    return () => dictation.leave(current);
  });

  $effect(() => {
    if (place != null && !disabled) return dictation.offer(place);
  });

  $effect(() => {
    if (disabled && running) void dictation.finish();
  });

  /** Keeps the focus and the caret in the text. */
  function keepFocus(event: MouseEvent): void {
    event.preventDefault();
  }

  async function toggle(): Promise<void> {
    if (place == null) return;
    const text = running ? null : await chooseText?.() ?? null;
    await dictation.toggle(place, text);
  }
</script>

{#if running && !pillElsewhere}
  <DictationPill />
{:else}
  <button
    type="button"
    class={buttonClass}
    aria-label={label}
    aria-pressed={pillElsewhere ? running : undefined}
    data-app-tooltip={disabledReason ?? label}
    disabled={disabled || place == null}
    data-dictation-control
    onmousedown={keepFocus}
    onclick={() => void toggle()}
  >
    <Mic size={iconSize} strokeWidth={iconStrokeWidth} aria-hidden="true" />
  </button>
{/if}
