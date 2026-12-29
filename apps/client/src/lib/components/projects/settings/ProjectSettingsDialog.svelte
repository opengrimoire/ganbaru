<script lang="ts">
  import { tick, untrack } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateIsolatingKeyboardLayer, activateModalFocus, trapModalTabKey } from "$lib/modal-focus";
  import type { ProjectSettingsDialogSubject, ProjectSettingsSection } from "$lib/projects/toolbar";
  import { APP_FLOATING_SURFACE_SELECTOR, cn } from "$lib/utils";
  import { portal } from "$lib/utils/portal";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import {
    beginLazyComponentLoad,
    rejectLazyComponentLoad,
    resolveLazyComponentLoad,
    type LazyComponentLoadState,
  } from "$lib/lazy-component-loader";
  import { loadProjectSettingsDialogPanel, type ProjectSettingsDialogPanel } from "./settings-panel-loader";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getProjectRoster, projectRosterSettled } from "$lib/stores/project-roster.svelte";

  /**
   * An editor of project settings, or of the defaults Calendar events start with, as a centered modal, fullscreen on
   * phones. The event defaults are short, so their dialog is as tall as its content; the other scopes keep one height
   * while their sections change. Pressing the backdrop or Escape asks to close through `onClose`, which guards unsaved
   * changes.
   */
  let {
    subject,
    initialSection = null,
    mobileLayout = false,
    onClose,
    onRevealInactive = () => undefined,
    onDirtyChange,
    suspended = false,
    onOpenIdleSettings,
    onOpenGroupDefaults,
  }: {
    /** What the dialog edits, which stays the same while it is open. */
    subject: ProjectSettingsDialogSubject;
    /** The section to open at, scrolled into view, or null to open at the top. */
    initialSection?: ProjectSettingsSection | null;
    mobileLayout?: boolean;
    onClose: () => void;
    /** Shows inactive projects, once a save makes this one inactive. */
    onRevealInactive?: () => void;
    onDirtyChange: (dirty: boolean) => void;
    /** Hides the dialog with its draft and releases the keyboard, while the person is in a place it sent them to. */
    suspended?: boolean;
    /** Opens the global idle settings from the event defaults. */
    onOpenIdleSettings?: () => void;
    /** Opens the event defaults of a group from those of its project, and runs `onReturn` once the person is back. */
    onOpenGroupDefaults?: (groupId: string, onReturn: () => void) => void;
  } = $props();

  /** How long the panel may wait for its members section before it shows with loaders in the missing places. */
  const MEMBERS_WAIT_LIMIT_MS = 500;

  const { t } = getLocalization();
  const projects = useProjects();
  const projectRoster = getProjectRoster();

  let dialog = $state<HTMLDivElement | null>(null);
  let panelLoad = $state.raw<LazyComponentLoadState<"panel", ProjectSettingsDialogPanel> | null>(null);
  /** Whether the panel may show: its members section has what it reads, or the wait for it reached its limit. */
  let membersReady = $state(false);
  /** Whether the current press started on the backdrop, so a drag out of a field does not close the dialog. */
  let pressedBackdrop = false;

  const title = $derived(dialogTitle(subject));
  /** Whether the project's agents read has answered, so the agents section opens with the panel instead of after it. */
  const rosterSettled = $derived(subject.scope !== "project" || projectRosterSettled(projectRoster.read(subject.projectId)));

  const panelShown = $derived(subject.scope !== "project" || membersReady);

  // The limit counts from the moment the panel is mounted behind the loader.
  $effect(() => {
    if (panelShown || !rosterSettled || panelLoad?.status !== "ready") return;
    const limit = setTimeout(() => { membersReady = true; }, MEMBERS_WAIT_LIMIT_MS);
    return () => clearTimeout(limit);
  });

  function dialogTitle(of: ProjectSettingsDialogSubject): string {
    if (of.scope !== "calendar") return of.scope === "project" ? t("projects.settings.title") : t("projects.settings.taskTitle");
    if (of.place.kind === "none") return t("projects.settings.defaultsWithoutProjectTitle");
    const owner = of.place.kind === "project" ? projects.projectById(of.place.id) : projects.groupById(of.place.id);
    return t("projects.settings.defaultsTitle", owner?.name ?? "");
  }

  /** Loads the panel body, ignoring results of a request a retry has replaced. */
  function loadPanel(): void {
    const loading = beginLazyComponentLoad(panelLoad, "panel");
    panelLoad = loading;
    loadProjectSettingsDialogPanel(subject.scope === "calendar" ? "defaults" : "settings").then(
      (panel) => {
        if (panelLoad) panelLoad = resolveLazyComponentLoad(panelLoad, "panel", loading.requestId, panel);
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
    if (subject.scope === "project") projectRoster.refresh(subject.projectId);
  });

  /**
   * Whether a menu, picker, or dialog opened above the settings owns Escape. Surfaces portal in the order they open, so
   * one that comes before the dialog in the document, such as the panel that opened it, is behind it.
   */
  function surfaceAbove(): boolean {
    const settings = dialog;
    if (!settings) return false;
    const surfaces = document.querySelectorAll(`${APP_FLOATING_SURFACE_SELECTOR}, [role='dialog'][aria-modal='true']`);
    return [...surfaces].some((surface) => (settings.compareDocumentPosition(surface) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0);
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

  // The dialog owns the keyboard and the focus only while it shows.
  $effect(() => {
    if (suspended) return;
    return untrack(() => {
      const deactivateKeyboard = activateIsolatingKeyboardLayer(handleKeydown);
      let deactivateFocus = (): void => undefined;
      let released = false;
      void tick().then(() => {
        if (dialog && !released) deactivateFocus = activateModalFocus(dialog, dialog);
      });
      return () => {
        released = true;
        deactivateKeyboard();
        deactivateFocus();
      };
    });
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  use:portal
  class={[mobileLayout ? "fixed inset-0 z-80" : "fixed inset-0 z-80 flex items-center justify-center p-4 max-sm:p-0", suspended && "hidden"]}
  inert={suspended}
  data-project-settings-scope={subject.scope}
  onpointerdown={(event) => { pressedBackdrop = event.target === event.currentTarget || (event.target instanceof Element && event.target.hasAttribute("data-backdrop")); }}
  onclick={() => { if (pressedBackdrop) onClose(); pressedBackdrop = false; }}
>
  <div class="surface-backdrop absolute inset-0" data-backdrop></div>
  <div
    bind:this={dialog}
    class={cn(mobileLayout
      ? "project-settings-dialog keyboard-skirt relative z-10 flex size-full flex-col bg-card [--keyboard-skirt-color:var(--card)] pt-(--safe-area-top) pr-(--safe-area-right) pb-(--safe-area-bottom) pl-(--safe-area-left) outline-none"
      : "project-settings-dialog surface-dialog relative z-10 flex w-full max-w-xl flex-col overflow-hidden outline-none max-sm:size-full max-sm:max-w-none max-sm:rounded-none max-sm:border-0",
      !mobileLayout && (subject.scope === "calendar" ? "min-h-48 max-h-[min(46rem,100%)] max-sm:max-h-none" : "h-[min(46rem,100%)]"))}
    role="dialog"
    aria-modal="true"
    aria-label={title}
    tabindex="-1"
    data-floating-root
    onclick={(event) => event.stopPropagation()}
    onpointerdown={(event) => event.stopPropagation()}
  >
    {#if panelLoad?.status === "ready" && rosterSettled}
      {@const panel = panelLoad.component}
      <!-- The panel reads behind the loader until its members are in place, so nothing arrives after it shows. -->
      {#if !panelShown}<div class="absolute inset-0 flex flex-col"><Loading label={title} /></div>{/if}
      <div class={panelShown ? "contents" : "invisible contents"} inert={!panelShown}>
        {#if panel.kind === "settings" && subject.scope !== "calendar"}
          {@const ProjectSettingsPanel = panel.component}
          <ProjectSettingsPanel
            projectId={subject.projectId}
            scope={subject.scope}
            {initialSection}
            presentation="popover"
            {onClose}
            {onRevealInactive}
            {onDirtyChange}
            onMembersSettled={() => { membersReady = true; }}
          />
        {:else if panel.kind === "defaults" && subject.scope === "calendar"}
          {#if subject.place.kind === "project"}
            {@const ProjectDefaultsPanel = panel.panels.project}
            <ProjectDefaultsPanel projectId={subject.place.id} {onClose} {onDirtyChange} {onOpenIdleSettings} {onOpenGroupDefaults} />
          {:else}
            {@const PlaceDefaultsPanel = panel.panels.place}
            <PlaceDefaultsPanel place={subject.place} {title} {onClose} {onDirtyChange} {onOpenIdleSettings} />
          {/if}
        {/if}
      </div>
    {:else if panelLoad?.status === "failed"}
      <Notice layout="fill" message={t("common.viewLoadFailed", title)} onRetry={loadPanel} />
    {:else}
      <Loading label={title} />
    {/if}
  </div>
</div>
