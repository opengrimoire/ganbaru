<!--
  @component
  One notice about the message being written, floating above the composer box in the same row shape as the scheduled
  messages summary. Composers show every lock, blocker, and error here, so the box keeps its size.
-->
<script lang="ts">
  import type { ComponentProps } from "svelte";
  import Notice from "$lib/components/ui/Notice.svelte";

  const notice: Omit<ComponentProps<typeof Notice>, "class" | "layout"> = $props();
</script>

<Notice {...notice} class="composer-notice" />

<style>
  /* The timeline scrolls behind the notice, so its background is opaque. */
  :global(.composer-notice) { margin:0 0.35rem 0.35rem; border-radius:0.55rem; background:color-mix(in srgb,var(--accent) 58%,var(--cal-bg)); padding:calc((2rem - 1lh) / 2) 0.35rem calc((2rem - 1lh) / 2) 0.55rem; font-size:calc(0.7rem * var(--type-scale)); }
  /* Two text actions leave too little width for the message, so they take their own line. */
  :global(.composer-notice:has(.notice-action-text + .notice-action-text)) { flex-wrap:wrap; }
  :global(.composer-notice:has(.notice-action-text + .notice-action-text) > .notice-message) { flex-basis:calc(100% - 3em); }
  :global(.composer-notice:has(.notice-action-text + .notice-action-text) > .notice-actions) { margin-left:auto; }
</style>
