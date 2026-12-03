<script lang="ts">
  import { tick } from "svelte";
  import ChevronsLeft from "@lucide/svelte/icons/chevrons-left";
  import ChevronsRight from "@lucide/svelte/icons/chevrons-right";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { suppressHoverOnToggle } from "$lib/utils/hover-suppression";

  /**
   * The docked sidebar of a Projects view that has no sidebar content of its own, which keeps only the button that
   * collapses it to a rail and expands it again. Views with their own explorer, such as Notes and Chat, show it there.
   */

  const projects = useProjects();
  const { t } = getLocalization();

  let expandButton = $state<HTMLButtonElement | null>(null);
  let collapseButton = $state<HTMLButtonElement | null>(null);

  const collapsed = $derived(projects.sidebarCollapsed);
  const observeCollapsedForHover = suppressHoverOnToggle();
  $effect(() => observeCollapsedForHover(collapsed));

  function setCollapsed(value: boolean): void {
    projects.sidebarCollapsed = value;
    void tick().then(() => (value ? expandButton : collapseButton)?.focus());
  }
</script>

<aside
  class="explorer-sidebar explorer-dock h-full min-h-0"
  class:explorer-dock-collapsed={collapsed}
  aria-label={t("projects.sidebar.label")}
  data-projects-sidebar
>
  <div class="explorer-dock-rail flex flex-col" aria-hidden={!collapsed} inert={!collapsed}>
    <div class="explorer-toolbar justify-center">
      <button
        bind:this={expandButton}
        type="button"
        class="explorer-icon"
        aria-label={t("projects.sidebar.expand")}
        aria-expanded="false"
        data-app-tooltip={t("projects.sidebar.expand")}
        onclick={() => setCollapsed(false)}
      >
        <ChevronsRight />
      </button>
    </div>
  </div>

  <div class="explorer-dock-content flex h-full min-h-0 flex-col" inert={collapsed}>
    <div class="explorer-toolbar justify-end">
      <button
        bind:this={collapseButton}
        type="button"
        class="explorer-icon"
        aria-label={t("projects.sidebar.collapse")}
        aria-expanded="true"
        data-app-tooltip={t("projects.sidebar.collapse")}
        onclick={() => setCollapsed(true)}
      >
        <ChevronsLeft />
      </button>
    </div>
  </div>
</aside>
