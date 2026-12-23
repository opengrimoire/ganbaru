<!--
  @component
  One package or library in Settings > About: its name, its details, and its license texts, which open below it.
-->
<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import type { Snippet } from "svelte";
  import { readLicenseParagraphs } from "$lib/vault/third-party-notices";

  let {
    name,
    texts = [],
    children,
  }: {
    name: string;
    /** Empty for a tool that only builds the app, whose row does not open. */
    texts?: readonly string[];
    /** The details under the name. */
    children: Snippet;
  } = $props();

  const textId = $props.id();
  let isOpen = $state(false);
</script>

<div>
  <div class="group relative flex items-center gap-4 px-1 py-1">
    <div class="min-w-0 flex-1 wrap-anywhere">
      {#if texts.length > 0}
        <!-- The button covers the whole row, and links in the details sit above it. -->
        <button
          type="button"
          aria-expanded={isOpen}
          aria-controls={textId}
          class="text-left text-[0.866667rem] text-foreground outline-none after:absolute after:inset-0 after:rounded-md focus-visible:after:outline-2 focus-visible:after:outline-ring"
          onclick={() => { isOpen = !isOpen; }}
        >{name}</button>
      {:else}
        <div class="text-[0.866667rem] text-foreground">{name}</div>
      {/if}
      <div class="mt-0.5 text-[0.8rem] leading-5 text-muted-foreground">{@render children()}</div>
    </div>
    {#if texts.length > 0}
      <!-- Rotation paints the icon above the button that covers the row, so the icon lets presses through. -->
      <ChevronDown
        size={16}
        strokeWidth={1.8}
        class={["pointer-events-none shrink-0 text-muted-foreground group-hover:text-foreground", isOpen && "rotate-180"]}
        aria-hidden="true"
      />
    {/if}
  </div>
  {#if isOpen}
    <div
      id={textId}
      class="mx-1 mt-2 flex flex-col gap-3 rounded-lg bg-muted/40 px-4 py-3 text-[0.866667rem] leading-6 text-foreground wrap-anywhere"
      lang="en"
      dir="ltr"
      data-selectable-content
    >
      {#each texts as text, index (index)}
        {#each readLicenseParagraphs(text) as paragraph, paragraphIndex (paragraphIndex)}
          <p class={["whitespace-pre-line", index > 0 && paragraphIndex === 0 && "pt-5"]}>{paragraph}</p>
        {/each}
      {/each}
    </div>
  {/if}
</div>
