<!--
  @component
  The words of a voice recording as text to read, select, and copy. The word being said is marked, and a press on a word
  plays the recording from there.
-->
<script lang="ts">
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import type { DictationWord } from "$lib/dictation/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { transcriptParts, transcriptText, transcriptWordAt } from "$lib/quick-notes/transcript";

  let {
    words,
    seconds,
    onPlayFrom,
  }: {
    words: readonly DictationWord[];
    /** The playback position, or `null` before playback starts. */
    seconds: number | null;
    onPlayFrom: (seconds: number) => void;
  } = $props();

  const { t } = getLocalization();

  let list = $state<HTMLElement | null>(null);
  const parts = $derived(transcriptParts(words));
  const current = $derived(seconds === null ? -1 : transcriptWordAt(words, seconds));

  /** Scrolls only the transcript, so the note keeps its place. */
  function reveal(word: HTMLElement, scroller: HTMLElement): void {
    const wordBox = word.getBoundingClientRect();
    const box = scroller.getBoundingClientRect();
    if (wordBox.top >= box.top && wordBox.bottom <= box.bottom) return;
    scroller.scrollTop += wordBox.top - box.top - (box.height - wordBox.height) / 3;
  }

  // One element changes at a time, so a long transcript needs no reactive state per word.
  $effect(() => {
    const word = parts.length > 0 ? list?.querySelector<HTMLElement>(`[data-word="${current}"]`) : null;
    if (!list || !word) return;
    word.dataset.current = "";
    reveal(word, list);
    return () => { delete word.dataset.current; };
  });

  function pressWord(event: MouseEvent): void {
    // The end of a text selection is a click too.
    if (window.getSelection()?.isCollapsed === false || !(event.target instanceof HTMLElement)) return;
    const word = words[Number(event.target.dataset.word ?? -1)];
    if (word) onPlayFrom(word.start);
  }
</script>

<div class="flex items-start gap-1">
  <!-- The seek bar above the text is the keyboard way to move through the recording. -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={list}
    class="quick-note-transcript min-w-0 flex-1 overflow-y-auto overscroll-contain py-1 pl-2 text-sm leading-relaxed wrap-break-word whitespace-pre-wrap select-text"
    onclick={pressWord}
  >{#each parts as part, index (index)}{part.before}<span data-word={index}>{part.text}</span>{/each}</div>
  <CopyButton
    text={transcriptText(words)}
    label={t("quickNotes.recordings.copyTranscript")}
    copiedLabel={t("quickNotes.recordings.transcriptCopied")}
    failedLabel={t("quickNotes.recordings.transcriptCopyFailed")}
  />
</div>

<style>
  .quick-note-transcript {
    max-height: 16rem;
  }

  .quick-note-transcript span {
    cursor: pointer;
    border-radius: 0.25rem;
  }

  /* The shadow widens the mark without moving the words around it. */
  .quick-note-transcript span:global([data-current]) {
    background: color-mix(in srgb, currentColor 22%, transparent);
    box-shadow: 0 0 0 0.125rem color-mix(in srgb, currentColor 22%, transparent);
  }
</style>
