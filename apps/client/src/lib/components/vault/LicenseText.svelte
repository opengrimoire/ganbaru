<!--
  @component
  A license text laid out to wrap at any width, always in the English it was written in.
-->
<script lang="ts">
  import type { LicenseBlock } from "$lib/utils/license-text";

  let { blocks }: { blocks: readonly LicenseBlock[] } = $props();
</script>

<div class="flex flex-col gap-3 text-sm leading-6 text-foreground wrap-break-word" lang="en" dir="ltr" data-selectable-content>
  {#each blocks as block, index (index)}
    {#if block.kind === "title"}
      <div class="pr-10 pb-2">
        <h2 class="text-base font-semibold leading-snug">{block.lines[0]}</h2>
        {#each block.lines.slice(1) as line, lineIndex (lineIndex)}
          <p class="text-xs text-muted-foreground">{line}</p>
        {/each}
      </div>
    {:else if block.kind === "heading"}
      <h3 class="pt-4 font-semibold">{block.text}</h3>
    {:else if block.kind === "section"}
      <h4 class="pt-2 font-semibold">{block.text}</h4>
    {:else if block.kind === "item"}
      <p class="pl-4">{block.text}</p>
    {:else if block.kind === "notice"}
      <div class="rounded-md bg-muted/40 px-3 py-2 text-xs leading-5">
        {#each block.lines as line, lineIndex (lineIndex)}
          <p>{line}</p>
        {/each}
      </div>
    {:else}
      <p>{block.text}</p>
    {/if}
  {/each}
</div>
