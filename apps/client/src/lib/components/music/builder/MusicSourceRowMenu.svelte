<!--
  @component
  The more actions button of a source row in Sources, with the actions that apply to the whole source.
-->
<script lang="ts">
  import MoreHorizontal from "@lucide/svelte/icons/ellipsis";
  import Trash2 from "@lucide/svelte/icons/trash";
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { projectMusicItemMenuLayout } from "$lib/music/builder/item-menu-layout";
  import { portal } from "$lib/utils/portal";

  let {
    name,
    canRepair = false,
    onRepair,
    onRemove,
  }: {
    name: string;
    /** Whether the source has a folder to choose again or issues to repair. */
    canRepair?: boolean;
    onRepair: () => void;
    onRemove: () => void;
  } = $props();

  const { t } = getLocalization();
  /** Estimated panel height used to place it above the button when there is no room below. */
  const PANEL_HEIGHT_PX = 96;
  let trigger = $state<HTMLButtonElement | null>(null);
  let panel = $state<HTMLElement | null>(null);
  let open = $state(false);
  let panelLeft = $state(0);
  let panelTop = $state(0);

  $effect(() => {
    if (!open) return;
    const closeForLayoutChange = (): void => close(false);
    window.addEventListener("resize", closeForLayoutChange);
    window.addEventListener("scroll", closeForLayoutChange, true);
    return () => {
      window.removeEventListener("resize", closeForLayoutChange);
      window.removeEventListener("scroll", closeForLayoutChange, true);
    };
  });

  function toggle(event: MouseEvent): void {
    event.stopPropagation();
    if (open) { close(); return; }
    if (!trigger) return;
    const layout = projectMusicItemMenuLayout({
      anchor: trigger.getBoundingClientRect(),
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
      panelWidth: FLOATING_WIDTH.sm,
      panelHeight: PANEL_HEIGHT_PX,
    });
    panelLeft = layout.panelLeft;
    panelTop = layout.panelTop;
    open = true;
    queueMicrotask(() => panel?.focus());
  }

  function close(restoreFocus = true): void {
    open = false;
    if (restoreFocus && trigger?.isConnected) queueMicrotask(() => trigger?.focus());
  }

  function choose(action: () => void): void {
    close(false);
    action();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || !open) return;
    event.preventDefault();
    event.stopPropagation();
    close();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="pointer-events-auto relative z-10">
  <button bind:this={trigger} type="button" class="menu-trigger" aria-label={t("music.builder.sourceActions", name)} aria-expanded={open} aria-haspopup="menu" onclick={toggle}><MoreHorizontal size={15} strokeWidth={1.7} /></button>

  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div use:portal class="fixed inset-0 z-70" onclick={() => close(false)}></div>
    <div
      bind:this={panel}
      use:portal
      class="surface-floating surface-floating-body fixed z-80 grid w-floating-sm outline-none"
      style={`left:${panelLeft}px;top:${panelTop}px`}
      role="menu"
      tabindex="-1"
      aria-label={t("music.builder.sourceActions", name)}
      data-app-shortcuts="ignore"
    >
      {#if canRepair}<button type="button" class="menu-item" role="menuitem" onclick={() => choose(onRepair)}><FolderSearch size={14} />{t("music.builder.repair")}</button>{/if}
      <button type="button" class="menu-item menu-item-destructive" role="menuitem" onclick={() => choose(onRemove)}><Trash2 size={14} />{t("music.builder.removeSource")}</button>
    </div>
  {/if}
</div>

<style>
  .menu-trigger { display: grid; height: 1.75rem; width: 1.75rem; place-items: center; border-radius: 0.375rem; color: var(--muted-foreground); opacity: 0.7; }
  .menu-trigger:hover, .menu-trigger:focus-visible, .menu-trigger[aria-expanded="true"] { background: var(--accent); color: var(--accent-foreground); opacity: 1; outline: none; }
</style>
