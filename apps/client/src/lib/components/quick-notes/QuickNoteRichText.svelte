<!--
  @component
  A Quick note body drawn as one block per line, with the line's heading on the block and each run's bold, italic,
  and underline on its own span. An empty line holds a line break instead of a filler character, which would end up in
  copied text. A container sets the heading sizes with `--quick-note-heading-1` and `--quick-note-heading-2`,
  relative to its text size.
-->
<script lang="ts">
  import type { QuickNoteHeading, QuickNoteTextRun } from "$lib/quick-notes/types";

  let { runs }: { runs: readonly QuickNoteTextRun[] } = $props();

  type VisiblePart = QuickNoteTextRun;

  interface VisibleLine {
    parts: VisiblePart[];
    /** The line's heading, taken from its first character or, on an empty line, from its line break. */
    heading: QuickNoteHeading | null;
  }

  function visibleLines(source: readonly QuickNoteTextRun[]): VisibleLine[] {
    const lines: VisibleLine[] = [{ parts: [], heading: null }];
    for (const run of source) {
      const parts = run.content.split("\n");
      for (let index = 0; index < parts.length; index += 1) {
        const content = parts[index] ?? "";
        const line = lines.at(-1);
        if (!line) continue;
        if (content) {
          line.parts.push({ ...run, content });
          line.heading ??= run.heading ?? 0;
        }
        if (index < parts.length - 1) {
          line.heading ??= run.heading ?? 0;
          lines.push({ parts: [], heading: null });
        }
      }
    }
    return lines;
  }

  const lines = $derived(visibleLines(runs));
</script>{#each lines as line}
  <div class="quick-note-line" data-notes-editor-line="true" data-heading={line.heading ? line.heading : undefined}>
    {#if line.parts.length === 0}
      <span data-notes-editor-sentinel="empty-line"><br /></span>
    {:else}
      {#each line.parts as part}
        <span
          class:font-semibold={part.bold}
          class:italic={part.italic}
          class:underline={part.underline}
          class="whitespace-pre-wrap wrap-break-word"
        >{part.content}</span>
      {/each}
    {/if}
  </div>
{/each}<style>
  .quick-note-line {
    display: block;
    line-height: inherit;
    min-height: 1lh;
  }

  .quick-note-line[data-heading] {
    font-weight: 600;
    line-height: 1.35;
  }

  .quick-note-line[data-heading="1"] {
    font-size: var(--quick-note-heading-1, 1.4em);
  }

  .quick-note-line[data-heading="2"] {
    font-size: var(--quick-note-heading-2, 1.18em);
  }
</style>
