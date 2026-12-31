<!-- @component The keys of one shortcut, drawn as keyboard keys. -->
<script lang="ts">
  import type { Component } from "svelte";
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";

  let { keys }: { keys: readonly string[] } = $props();

  function arrowIconForKey(key: string): Component | undefined {
    if (key === "Arrow left") return ArrowLeft;
    if (key === "Arrow right") return ArrowRight;
    if (key === "Arrow up") return ArrowUp;
    if (key === "Arrow down") return ArrowDown;
    return undefined;
  }
</script>

<span class="flex flex-wrap items-center gap-1">
  {#each keys as part, i}
    {#if i > 0}
      <span class="text-[0.733333rem] leading-5 text-muted-foreground">+</span>
    {/if}
    {@const ArrowIcon = arrowIconForKey(part)}
    <kbd
      class="inline-flex min-h-6 items-center justify-center rounded border border-border bg-background px-1.5 py-0.5 font-mono text-[0.733333rem] leading-5 text-foreground shadow-sm"
      aria-label={ArrowIcon ? part : undefined}
      title={ArrowIcon ? part : undefined}
    >
      {#if ArrowIcon}
        <ArrowIcon size={13} strokeWidth={2.1} aria-hidden="true" />
      {:else}
        {part}
      {/if}
    </kbd>
  {/each}
</span>
