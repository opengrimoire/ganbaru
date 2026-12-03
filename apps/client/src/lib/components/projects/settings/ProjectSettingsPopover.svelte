<script lang="ts">
  import CollectionPanel from "$lib/components/collections/CollectionPanel.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    PROJECT_SETTINGS_PANEL_MAX_HEIGHT,
    projectToolbarPanelGeometry,
    type ProjectSettingsPanelScope,
  } from "$lib/projects/toolbar";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import { APP_FLOATING_SURFACE_SELECTOR, isAppFloatingSurfaceTarget } from "$lib/utils";
  import { portal } from "$lib/utils/portal";
  import ProjectSettingsPanel from "./ProjectSettingsPanel.svelte";

  /**
   * A project settings draft editor floating beside the header button that opened it, or inset fullscreen on phones.
   * Pressing outside it or Escape asks to close through `onClose`, which guards unsaved changes.
   */
  let {
    projectId,
    scope,
    trigger,
    mobileLayout = false,
    onClose,
    onRevealInactive,
    onDirtyChange,
  }: {
    projectId: string;
    scope: ProjectSettingsPanelScope;
    /** Header button the panel opens beside; presses on it leave closing to its own toggle. */
    trigger: () => HTMLElement | null;
    mobileLayout?: boolean;
    onClose: () => void;
    onRevealInactive: () => void;
    onDirtyChange: (dirty: boolean) => void;
  } = $props();

  const PANEL_WIDTH = 430;

  const viewport = getViewport();
  const { t } = getLocalization();

  let panelElement = $state<HTMLDivElement | null>(null);
  let panelStyle = $state("");
  let geometryFrame: number | null = null;

  /** Position the panel beside its trigger, or inset fullscreen on mobile. */
  function refreshGeometry(): void {
    geometryFrame = null;
    if (mobileLayout) {
      panelStyle = [
        "left: calc(var(--safe-area-left) + 0.5rem)",
        "right: calc(var(--safe-area-right) + 0.5rem)",
        "top: calc(var(--safe-area-top) + var(--mobile-topbar-h) + 0.5rem)",
        "bottom: calc(var(--safe-area-bottom) + 0.5rem)",
        "width: auto",
        "max-height: none",
      ].join("; ");
      return;
    }
    const anchor = trigger();
    if (!anchor) return;
    const rect = anchor.getBoundingClientRect();
    const geometry = projectToolbarPanelGeometry({
      anchorLeft: rect.left,
      anchorRight: rect.right,
      anchorTop: rect.top,
      anchorBottom: rect.bottom,
      viewportWidth: viewport.width,
      viewportHeight: viewport.height,
      preferredWidth: PANEL_WIDTH,
      preferredHeight: PROJECT_SETTINGS_PANEL_MAX_HEIGHT,
    });
    panelStyle = [
      `left: ${Math.round(geometry.left)}px`,
      `top: ${Math.round(geometry.top)}px`,
      `width: ${Math.round(geometry.width)}px`,
      `height: ${Math.round(geometry.maxHeight)}px`,
      `max-height: ${Math.round(geometry.maxHeight)}px`,
    ].join("; ");
  }

  /** Coalesce position updates while the panel is open. */
  function requestGeometryRefresh(): void {
    if (geometryFrame !== null) cancelAnimationFrame(geometryFrame);
    geometryFrame = requestAnimationFrame(refreshGeometry);
  }

  /** Route outside presses through the unsaved draft guard. */
  function handlePointerDown(event: PointerEvent): void {
    const target = event.target;
    if (!(target instanceof Node)) return;
    if (target instanceof Element && target.closest("[role='dialog'][aria-modal='true']")) return;
    if (isAppFloatingSurfaceTarget(target)) return;
    if (trigger()?.contains(target) || panelElement?.contains(target)) return;
    onClose();
  }

  /** Let nested pickers dismiss before asking to close the draft. */
  function handleKeydown(event: KeyboardEvent): void {
    if (event.defaultPrevented || event.key !== "Escape") return;
    const floating = event.target instanceof Element ? event.target.closest(APP_FLOATING_SURFACE_SELECTOR) : null;
    if (floating && floating !== panelElement) return;
    if (panelElement?.querySelector(APP_FLOATING_SURFACE_SELECTOR)) return;
    if (document.querySelector("[role='dialog'][aria-modal='true']")) return;
    event.preventDefault();
    event.stopPropagation();
    onClose();
  }

  $effect(() => {
    void viewport.width;
    void viewport.height;
    void mobileLayout;
    requestGeometryRefresh();
  });

  $effect(() => {
    window.addEventListener("scroll", requestGeometryRefresh, true);
    window.addEventListener("resize", requestGeometryRefresh);
    return () => {
      window.removeEventListener("scroll", requestGeometryRefresh, true);
      window.removeEventListener("resize", requestGeometryRefresh);
      if (geometryFrame !== null) {
        cancelAnimationFrame(geometryFrame);
        geometryFrame = null;
      }
    };
  });
</script>

<svelte:window onpointerdown={handlePointerDown} onkeydown={handleKeydown} />

<div use:portal class="fixed z-80" style={panelStyle} data-project-settings-scope={scope}>
  <CollectionPanel
    bind:element={panelElement}
    class="h-full"
    label={scope === "project" ? t("projects.settings.title") : t("projects.settings.taskTitle")}
  >
    <ProjectSettingsPanel
      {projectId}
      {scope}
      presentation="popover"
      {onClose}
      {onRevealInactive}
      {onDirtyChange}
    />
  </CollectionPanel>
</div>
