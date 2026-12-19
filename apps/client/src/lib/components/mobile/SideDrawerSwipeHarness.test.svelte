<script lang="ts">
  import { provideSideDrawers } from "$lib/mobile/side-drawers.svelte";
  import MobileSideDrawer from "./MobileSideDrawer.svelte";

  /** One drawer of the harness, whose open state the test holds. */
  export interface HarnessDrawer {
    label: string;
    side: "start" | "end";
    swipeOpens: boolean;
    open: boolean;
  }

  let { entries }: { entries: HarnessDrawer[] } = $props();

  const drawers = provideSideDrawers();
  let page = $state<HTMLDivElement | null>(null);

  $effect(() => {
    if (!page) return;
    return drawers.attachPage(page);
  });
</script>

<div data-mobile-drawer-host>
  <div bind:this={page} data-mobile-drawer-page></div>
  {#each entries as entry (entry.label)}
    <MobileSideDrawer
      side={entry.side}
      open={entry.open}
      enabled={() => true}
      swipeOpens={entry.swipeOpens}
      label={entry.label}
      onOpen={() => { entry.open = true; }}
      onClose={() => { entry.open = false; }}
    >
      <p data-drawer={entry.label}>{entry.label}</p>
    </MobileSideDrawer>
  {/each}
</div>
