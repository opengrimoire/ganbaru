<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /** The ordinary page that a drawn browser shows behind what a scene is about. */
  let props: HTMLAttributes<HTMLDivElement> = $props();

  /** The widths of the page's lines, as fractions of their room. */
  const LINE_WIDTHS = [0.9, 0.75, 0.82, 0.4];
</script>

<div {...props} class="flex min-h-0 flex-1 flex-col gap-3 px-6 pt-6">
  <span class="h-3.5 w-2/5 rounded-full bg-foreground/15"></span>
  {#each LINE_WIDTHS as lineWidth, index (index)}
    <span class="h-2 rounded-full bg-foreground/8" style:width={`${lineWidth * 100}%`}></span>
  {/each}
</div>
