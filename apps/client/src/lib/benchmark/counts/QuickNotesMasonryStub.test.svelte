<script lang="ts">
  /**
   * Bench stand-in for `QuickNotesMasonry`: one element and one pin button per note, so a count bench can mount the
   * real Quick notes panel with hundreds of notes without paying for card rendering in jsdom. The panel's reads and
   * writes stay real; only the card layout is replaced.
   */
  import type { QuickNote } from "$lib/quick-notes/types";

  let { notes, onPin }: {
    notes: readonly QuickNote[];
    onPin: (note: QuickNote, pinned: boolean) => void;
  } = $props();
</script>

{#each notes as note (note.id)}
  <div data-quick-note-id={note.id}>
    <button type="button" aria-label={note.pinned ? "Unpin note" : "Pin note"} onclick={() => onPin(note, !note.pinned)}></button>
  </div>
{/each}
