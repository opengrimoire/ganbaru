<script lang="ts">
  import type { NotesBlockTextView } from "$lib/api/notes/conflicts";
  import NotesRichTextInline from "$lib/components/notes/rich-text/NotesRichTextInline.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { notesBlockTextViewIsEmpty } from "$lib/notes/conflicts/presentation";

  /**
   * One version of a block's text on a conflict card, with its formatting, links, and mentions; table cells sit side
   * by side and a caption follows on its own line. Without a valid view it shows the version's plain text.
   */
  let {
    view,
    text,
  }: {
    view: NotesBlockTextView | null;
    /** Plain text of the version, shown when there is no view. */
    text: string;
  } = $props();

  const { t } = getLocalization();
  const empty = $derived(view ? notesBlockTextViewIsEmpty(view) : !text.trim());
</script>

<div class="max-h-40 min-w-0 overflow-y-auto whitespace-pre-wrap wrap-anywhere">
  {#if empty}
    <span class="text-muted-foreground">{t("notes.conflict.empty")}</span>
  {:else if view}
    {#if view.richText && view.richText.length > 0}
      <div><NotesRichTextInline richText={view.richText} /></div>
    {/if}
    {#if view.cells}
      <div class="flex flex-wrap gap-x-3 gap-y-1">
        {#each view.cells as cell, index (index)}
          <div class="min-w-0 border-l border-border pl-2 first:border-l-0 first:pl-0">
            <NotesRichTextInline richText={cell} />
          </div>
        {/each}
      </div>
    {/if}
    {#if view.caption && view.caption.length > 0}
      <div class="text-muted-foreground"><NotesRichTextInline richText={view.caption} /></div>
    {/if}
  {:else}
    {text}
  {/if}
</div>
