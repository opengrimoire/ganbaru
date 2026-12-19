<script lang="ts">
  import { provideSideDrawers } from "$lib/mobile/side-drawers.svelte";
  import MobileSideDrawer from "./MobileSideDrawer.svelte";

  let {
    open,
    enabled,
    onOpen,
    onClose,
  }: { open: () => boolean; enabled: () => boolean; onOpen: () => void; onClose: () => void } = $props();

  const drawers = provideSideDrawers();
  let page = $state<HTMLDivElement | null>(null);

  $effect(() => {
    if (!page) return;
    return drawers.attachPage(page);
  });
</script>

<div data-mobile-drawer-host>
  <div bind:this={page} data-mobile-drawer-page></div>
  <MobileSideDrawer side="end" open={open()} {enabled} label="Tabs" lazy {onOpen} {onClose}>
    <p data-drawer-content>Tab grid</p>
  </MobileSideDrawer>
</div>
