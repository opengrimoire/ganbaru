<!--
  @component
  The main button of a Chat composer. It sends or saves the message, and dictates into the editor while there is nothing
  to send. Dictated words turn it into Send, and only the user presses that.
-->
<script lang="ts">
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDictation } from "$lib/stores/dictation.svelte";

  let { place, saves, dictates, disabled, blocked, busy = false, label, tooltip, onSend }: {
    /** The editor that takes dictated words. */
    place: HTMLElement | undefined;
    /** Whether the button saves a message that was already written. */
    saves: boolean;
    /** Whether the button dictates, because the user can write but there is nothing to send. */
    dictates: boolean;
    /** Whether there is nothing to send or save now. */
    disabled: boolean;
    /** Whether something the user must solve first holds the message. */
    blocked: boolean;
    busy?: boolean;
    /** Accessible name of the button while it sends or saves. */
    label: string;
    /** Tooltip of the button while it sends or saves. */
    tooltip: string;
    onSend: () => void;
  } = $props();

  const { t } = getLocalization();
  const dictation = getDictation();

  const dictating = $derived(place !== undefined && dictation.hearsAt(place));
  const dictationLabel = $derived(dictating ? t("dictation.stop") : t("dictation.start"));

  /** Keeps the focus and the caret in the editor while the button dictates. */
  function keepFocus(event: MouseEvent): void {
    if (dictates) event.preventDefault();
  }

  function press(event: MouseEvent): void {
    if (!dictates) onSend();
    // The second press of a double press on Send arrives after the composer cleared.
    else if (event.detail <= 1 && place) void dictation.toggle(place);
  }
</script>

<button
  type="button"
  class="send-button"
  data-action={dictates ? "dictate" : saves ? "save" : "send"}
  disabled={dictates ? place === undefined : disabled}
  aria-disabled={!dictates && blocked}
  aria-busy={busy}
  aria-label={dictates ? dictationLabel : label}
  data-app-tooltip={dictates ? dictationLabel : tooltip}
  onmousedown={keepFocus}
  onclick={press}
>
  {#if dictates}
    <AudioLines size={16} aria-hidden="true" />
  {:else if busy}
    <LoaderCircle size={16} class="animate-spin" aria-hidden="true" />
  {:else}
    <ArrowUp size={16} aria-hidden="true" />
  {/if}
</button>

<style>
  .send-button { display:grid; width:var(--composer-button-size); height:var(--composer-button-size); flex:0 0 auto; place-items:center; border-radius:999px; background:color-mix(in srgb,var(--primary) 92%,transparent); color:var(--primary-foreground); box-shadow:0 2px 7px color-mix(in srgb,var(--primary) 22%,transparent); transition:transform 120ms ease,filter 120ms ease; }.send-button:hover:not(:disabled) { filter:brightness(1.04); transform:scale(1.04); }.send-button:disabled,.send-button[aria-disabled="true"] { opacity:0.45; }
  @media (pointer:coarse) { .send-button { min-width:2.75rem; min-height:2.75rem; padding:calc((2.75rem - var(--composer-send-visual-size)) / 2); background-clip:content-box; box-shadow:none; filter:drop-shadow(0 2px 4px color-mix(in srgb,var(--primary) 22%,transparent)); } }
  @media (prefers-reduced-motion:reduce) { .send-button { transition:none; } }
</style>
