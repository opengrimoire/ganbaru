<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateIsolatingKeyboardLayer, activateModalFocus, trapModalTabKey } from "$lib/modal-focus";
  import type { ProjectSettingsPanelScope, ProjectSettingsSection } from "$lib/projects/toolbar";
  import { APP_FLOATING_SURFACE_SELECTOR } from "$lib/utils";
  import { portal } from "$lib/utils/portal";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import {
    beginLazyComponentLoad,
    rejectLazyComponentLoad,
    resolveLazyComponentLoad,
    type LazyComponentLoadState,
  } from "$lib/lazy-component-loader";
  import { loadProjectSettingsPanel, type ProjectSettingsPanelComponent } from "./settings-panel-loader";
  import { getProjectRoster, projectRosterSettled } from "$lib/stores/project-roster.svelte";

  /**
   * The project settings draft editor as a centered modal, fullscreen on phones. Pressing the backdrop or Escape asks to
   * close through `onClose`, which guards unsaved changes.
   */
  let {
    projectId,
    scope,
    initialSection = null,
    mobileLayout = false,
    onClose,
    onRevealInactive,
    onDirtyChange,
  }: {
    projectId: string;
    scope: ProjectSettingsPanelScope;
    /** The section to open at, scrolled into view, or null to open at the top. */
    initialSection?: ProjectSettingsSection | null;
    mobileLayout?: boolean;
    onClose: () => void;
    onRevealInactive: () => void;
    onDirtyChange: (dirty: boolean) => void;
  } = $props();

  const { t } = getLocalization();
  const projectRoster = getProjectRoster();

  let dialog = $state<HTMLDivElement | null>(null);
  let panelLoad = $state.raw<LazyComponentLoadState<"panel", ProjectSettingsPanelComponent> | null>(null);
  /** Whether the current press started on the backdrop, so a drag out of a field does not close the dialog. */
  let pressedBackdrop = false;

  const title = $derived(scope === "project" ? t("projects.settings.title") : t("projects.settings.taskTitle"));
  /** Whether the project's agents read has answered, so the agents section opens with the panel instead of after it. */
  const rosterSettled = $derived(scope !== "project" || projectRosterSettled(projectRoster.read(projectId)));

  /** Loads the panel body, ignoring results of a request a retry has replaced. */
  function loadPanel(): void {
    const loading = beginLazyComponentLoad(panelLoad, "panel");
    panelLoad = loading;
    loadProjectSettingsPanel().then(
      (component) => {
        if (panelLoad) panelLoad = resolveLazyComponentLoad(panelLoad, "panel", loading.requestId, component);
      },
      (error: unknown) => {
        console.error("load project settings panel failed", error);
        if (panelLoad) panelLoad = rejectLazyComponentLoad(panelLoad, "panel", loading.requestId, error);
      },
    );
  }

  loadPanel();
  // The agents section reads the project roster; starting it beside the panel load lets the section show it at once.
  untrack(() => {
    if (scope === "project") projectRoster.refresh(projectId);
  });

  /** Whether a menu, picker, or dialog opened above the settings owns Escape. */
  function surfaceAbove(): boolean {
    if (!dialog) return false;
    const floating = [...document.querySelectorAll(APP_FLOATING_SURFACE_SELECTOR)];
    if (floating.some((surface) => surface !== dialog && !surface.contains(dialog))) return true;
    const modals = [...document.querySelectorAll("[role='dialog'][aria-modal='true']")];
    return modals.some((modal) => modal !== dialog && !modal.contains(dialog));
  }

  /**
   * Keeps Tab inside the dialog and closes it on Escape unless a surface above it owns the key. Other keys reach the
   * controls inside, while the app's window shortcuts stay inactive.
   */
  function handleKeydown(event: KeyboardEvent): boolean {
    if (!dialog || surfaceAbove()) return false;
    if (event.key === "Tab") return trapModalTabKey(dialog, event);
    if (event.key !== "Escape") return false;
    event.preventDefault();
    onClose();
    return true;
  }

  onMount(() => {
    const deactivateKeyboard = activateIsolatingKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, dialog);
    });
    return () => {
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  use:portal
  class={mobileLayout ? "fixed inset-0 z-80" : "fixed inset-0 z-80 flex items-center justify-center p-4 max-sm:p-0"}
  data-project-settings-scope={scope}
  onpointerdown={(event) => { pressedBackdrop = event.target === event.currentTarget || (event.target instanceof Element && event.target.hasAttribute("data-backdrop")); }}
  onclick={() => { if (pressedBackdrop) onClose(); pressedBackdrop = false; }}
>
  <div class="surface-backdrop absolute inset-0" data-backdrop></div>
  <div
    bind:this={dialog}
    class={mobileLayout
      ? "project-settings-dialog keyboard-skirt relative z-10 flex size-full flex-col bg-card [--keyboard-skirt-color:var(--card)] pt-(--safe-area-top) pr-(--safe-area-right) pb-(--safe-area-bottom) pl-(--safe-area-left) outline-none"
      : "project-settings-dialog surface-dialog relative z-10 flex h-[min(46rem,100%)] w-full max-w-xl flex-col overflow-hidden outline-none max-sm:size-full max-sm:max-w-none max-sm:rounded-none max-sm:border-0"}
    role="dialog"
    aria-modal="true"
    aria-label={title}
    tabindex="-1"
    data-floating-root
    onclick={(event) => event.stopPropagation()}
    onpointerdown={(event) => event.stopPropagation()}
  >
    {#if panelLoad?.status === "ready" && rosterSettled}
      {@const ProjectSettingsPanel = panelLoad.component}
      <ProjectSettingsPanel
        {projectId}
        {scope}
        {initialSection}
        presentation="popover"
        {onClose}
        {onRevealInactive}
        {onDirtyChange}
      />
    {:else if panelLoad?.status === "failed"}
      <Notice layout="fill" message={t("common.viewLoadFailed", title)} onRetry={loadPanel} />
    {:else}
      <Loading label={title} />
    {/if}
  </div>
</div>
