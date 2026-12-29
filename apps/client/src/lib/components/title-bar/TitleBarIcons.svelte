<script lang="ts">
  import CircleGauge from "@lucide/svelte/icons/circle-gauge";
  import CircleQuestionMark from "@lucide/svelte/icons/circle-question-mark";
  import Music from "@lucide/svelte/icons/eighth-notes";
  import MoreHorizontal from "@lucide/svelte/icons/ellipsis";
  import Moon from "@lucide/svelte/icons/moon";
  import Settings from "@lucide/svelte/icons/settings";
  import StickyNote from "@lucide/svelte/icons/sticky-note";
  import Sun from "@lucide/svelte/icons/sun";
  import { onDestroy, onMount } from "svelte";
  import PomodoroMenuContent from "$lib/components/pomodoro/PomodoroMenuContent.svelte";
  import PomodoroProgressRing from "$lib/components/pomodoro/PomodoroProgressRing.svelte";
  import SyncDevicesControl from "$lib/components/sync/devices/SyncDevicesControl.svelte";
  import UpdatesControl from "$lib/components/updates/UpdatesControl.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatShortcut, NEW_QUICK_NOTE_SHORTCUT } from "$lib/keyboard-shortcuts";
  import { focusSessionButtonLabel } from "$lib/pomodoro/session-text";
  import { focusSessionPaused } from "$lib/pomodoro/session-view";
  import { getFocusSession } from "$lib/stores/focus-session.svelte";
  import { getMusicPlayer } from "$lib/stores/music-player.svelte";
  import { isTitleBarControlId, type TitleBarControlId, type TitleBarIconId } from "$lib/stores/preference-options";
  import { cn } from "$lib/utils";
  import { mergeReorderedSubset, movedToIndex } from "$lib/utils/sidebar-order";
  import { createSortableDrag } from "$lib/utils/sortable-drag.svelte";
  import { TITLE_BAR_SHORTCUTS } from "$lib/windows/title-bar-shortcuts";
  import TitleBarNotifications from "./TitleBarNotifications.svelte";

  /**
   * The icons at the end of the title bar, before the window controls. Dragging one along the row reorders them; the
   * "More" menu that takes icons a narrow window has no room for always stays last.
   */
  let {
    order,
    controlVisible,
    notificationsAvailable,
    quickNotesOpen,
    musicPanelOpen,
    themeIsDark,
    lockedByThemeEditor,
    showPomodoroMenu = $bindable(),
    showNotifications = $bindable(),
    showOverflow = $bindable(),
    overflowControls,
    onReorder,
    onMenuOpened,
    onToggleQuickNotes,
    onToggleMusic,
    onToggleTheme,
    onTogglePerformance,
    onOpenSettings,
    onOpenHelp,
    onNotificationsOpened,
    onActivateOverflow,
    onOverflowOpened,
  }: {
    /** Every icon in the order it shows, hidden ones included. */
    order: readonly TitleBarIconId[];
    /** Whether an icon the person can hide shows in the row now. */
    controlVisible: (id: TitleBarControlId) => boolean;
    /** Whether this window has the notifications list, which only the main window does. */
    notificationsAvailable: boolean;
    quickNotesOpen: boolean;
    musicPanelOpen: boolean;
    themeIsDark: boolean;
    lockedByThemeEditor: boolean;
    showPomodoroMenu: boolean;
    showNotifications: boolean;
    showOverflow: boolean;
    overflowControls: Array<{ id: TitleBarControlId; label: string; disabled: boolean }>;
    onReorder: (order: string[]) => void;
    /** Called when the Pomodoro, updates, or devices menu opens, so the title bar can close its other surfaces. */
    onMenuOpened: () => void;
    onToggleQuickNotes: () => void;
    onToggleMusic: () => void;
    onToggleTheme: () => void;
    onTogglePerformance: () => void;
    onOpenSettings: () => void;
    /** Temporary entry to replay the onboarding tour during development. */
    onOpenHelp: () => void;
    onNotificationsOpened: () => void;
    onActivateOverflow: (id: TitleBarControlId) => void;
    onOverflowOpened: () => void;
  } = $props();

  const musicPlayer = getMusicPlayer();
  const session = getFocusSession();
  onMount(() => session.follow());
  const { t } = getLocalization();

  const ICON_COLOR_CLASS = "text-foreground/68 dark:text-white/76";
  const RING_PROGRESS_CLASS = `${ICON_COLOR_CLASS} stroke-foreground/68 dark:stroke-white/76`;
  const RING_TRACK_CLASS = "stroke-foreground/20 dark:stroke-white/20";
  const BUTTON_CLASS = "flex size-7 items-center justify-center rounded-lg transition-colors";
  const ICON_STROKE_WIDTH = 1.5;
  const ICON_SIZE = 14;
  const POMODORO_RING_SIZE = ICON_SIZE + 0.5;
  const VOLUME_STEP = 0.05;

  const musicVolumeTooltipLine = $derived(t("titleBar.music.volumeTooltip", musicPlayer.volumePercentLabel));
  const pomodoroButtonTooltip = $derived(
    `${focusSessionButtonLabel(t, session.view)}\n${musicVolumeTooltipLine}`,
  );
  const musicButtonTooltip = $derived(
    `${t("titleBar.tab.withShortcut", t("titleBar.control.music"), formatShortcut(TITLE_BAR_SHORTCUTS.music))}\n${musicVolumeTooltipLine}`,
  );
  /** Whether the updates indicator shows, which depends on there being an update. */
  let updatesVisible = $state(false);

  /** Whether an icon takes room in the row. */
  function iconVisible(id: TitleBarIconId): boolean {
    if (id === "updates") return updatesVisible;
    if (id === "notifications" && !notificationsAvailable) return false;
    return !isTitleBarControlId(id) || controlVisible(id);
  }

  const visibleIds = $derived(order.filter(iconVisible));
  /**
   * The icons that stay in the page: the visible ones, the updates indicator, which watches for updates and owns its
   * dialogs, and the notifications list, which opens from its shortcut while its button is hidden.
   */
  const mountedIds = $derived(
    order.filter((id) => iconVisible(id) || id === "updates" || (id === "notifications" && notificationsAvailable)),
  );

  const drag = createSortableDrag({
    axis: "x",
    getIds: () => visibleIds,
    commit: (id, targetIndex) => onReorder(mergeReorderedSubset(order, movedToIndex(visibleIds, id, targetIndex))),
  });
  onDestroy(() => drag.reset());

  /** Start a drag from the icon's own button; the panels that open inside its slot keep their presses. */
  function handlePointerDown(event: PointerEvent & { currentTarget: HTMLElement }, id: TitleBarIconId): void {
    const trigger = event.currentTarget.querySelector("button");
    if (event.target instanceof Node && trigger?.contains(event.target)) drag.pointerDown(event, id);
  }

  function buttonClass(active: boolean, disabled = false): string {
    return cn(
      BUTTON_CLASS,
      active ? "bg-sidebar-accent text-foreground" : ICON_COLOR_CLASS,
      disabled ? "cursor-not-allowed opacity-40" : !active && "hover:bg-sidebar-accent",
    );
  }

  function togglePomodoroMenu(): void {
    showPomodoroMenu = !showPomodoroMenu;
    if (showPomodoroMenu) onMenuOpened();
  }

  function closeForSiblingMenu(): void {
    showPomodoroMenu = false;
    onMenuOpened();
  }

  function toggleOverflow(): void {
    showOverflow = !showOverflow;
    if (showOverflow) onOverflowOpened();
  }

  function snappedVolume(value: number): number {
    if (!Number.isFinite(value)) return musicPlayer.volumeControlValue;
    return Number((Math.round(value / VOLUME_STEP) * VOLUME_STEP).toFixed(2));
  }

  export function handleVolumeWheel(event: WheelEvent): void {
    event.preventDefault();
    event.stopPropagation();
    if (event.ctrlKey) return;
    const delta = event.deltaY === 0 ? -event.deltaX : event.deltaY;
    if (delta === 0) return;
    void musicPlayer.setVolume(snappedVolume(musicPlayer.volumeControlValue + (delta > 0 ? -VOLUME_STEP : VOLUME_STEP)));
  }
</script>

{#snippet icon(id: TitleBarIconId)}
  {#if id === "updates"}
    <UpdatesControl bind:visible={updatesVisible} onOpened={closeForSiblingMenu} />
  {:else if id === "pomodoro"}
    <button
      type="button"
      onclick={togglePomodoroMenu}
      onwheel={handleVolumeWheel}
      class={buttonClass(showPomodoroMenu)}
      title={pomodoroButtonTooltip}
      aria-haspopup="menu"
      aria-expanded={showPomodoroMenu}
    >
      <PomodoroProgressRing
        active={session.view.kind === "session"}
        remainingSeconds={session.view.kind === "session" ? session.view.remainingSeconds : 0}
        totalSeconds={session.view.kind === "session" ? session.view.totalSeconds : 0}
        paused={focusSessionPaused(session.view)}
        pausedPulseAmount={session.pausedPulseAmount}
        size={POMODORO_RING_SIZE}
        trackClass={RING_TRACK_CLASS}
        progressClass={RING_PROGRESS_CLASS}
      />
    </button>
    {#if showPomodoroMenu}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="fixed inset-0 z-40"
        onclick={() => { showPomodoroMenu = false; }}
        onkeydown={(event) => { if (event.key === "Escape") showPomodoroMenu = false; }}
        onwheel={handleVolumeWheel}
      ></div>
      <div
        class="surface-floating surface-floating-body absolute right-0 top-9 z-50 w-floating-sm"
        onwheel={handleVolumeWheel}
      >
        <PomodoroMenuContent onDismiss={() => { showPomodoroMenu = false; }} onOpenMusic={onToggleMusic} />
      </div>
    {/if}
  {:else if id === "syncDevices"}
    <SyncDevicesControl platform="desktop" presentation="desktop" onOpened={closeForSiblingMenu} />
  {:else if id === "quickNotes"}
    <button
      type="button"
      onclick={onToggleQuickNotes}
      class={buttonClass(quickNotesOpen)}
      title={t("shortcutList.quickNotesTooltip", formatShortcut(TITLE_BAR_SHORTCUTS.quickNotes), formatShortcut(NEW_QUICK_NOTE_SHORTCUT))}
      aria-label={t("titleBar.control.quickNotes")}
      aria-haspopup="dialog"
      aria-expanded={quickNotesOpen}
    >
      <StickyNote size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
    </button>
  {:else if id === "music"}
    <button
      type="button"
      onclick={onToggleMusic}
      onwheel={handleVolumeWheel}
      class={buttonClass(musicPanelOpen)}
      title={musicButtonTooltip}
      aria-label={t("titleBar.control.music")}
      aria-haspopup="dialog"
      aria-expanded={musicPanelOpen}
    >
      <Music size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
    </button>
  {:else if id === "theme"}
    <button
      type="button"
      onclick={onToggleTheme}
      disabled={lockedByThemeEditor}
      class={buttonClass(false, lockedByThemeEditor)}
      title={lockedByThemeEditor
        ? t("titleBar.theme.disabledWhileEditing")
        : t(
          themeIsDark ? "titleBar.theme.switchToLight" : "titleBar.theme.switchToDark",
          formatShortcut(TITLE_BAR_SHORTCUTS.themeToggle),
        )}
    >
      {#if themeIsDark}
        <Sun size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
      {:else}
        <Moon size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
      {/if}
    </button>
  {:else if id === "performance"}
    <button
      type="button"
      onclick={onTogglePerformance}
      class={buttonClass(false)}
      title={t("titleBar.diagnosticsWithShortcut", formatShortcut(TITLE_BAR_SHORTCUTS.diagnostics))}
    >
      <CircleGauge size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
    </button>
  {:else if id === "help"}
    <!-- Temporary entry to replay the onboarding tour during development. -->
    <button
      type="button"
      onclick={onOpenHelp}
      class={buttonClass(false)}
      title={t("titleBar.help")}
      aria-label={t("titleBar.help")}
    >
      <CircleQuestionMark size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
    </button>
  {:else if id === "notifications"}
    <TitleBarNotifications
      bind:open={showNotifications}
      showButton={controlVisible("notifications")}
      disabled={lockedByThemeEditor}
      onOpened={onNotificationsOpened}
    />
  {:else if id === "settings"}
    <button
      type="button"
      onclick={onOpenSettings}
      disabled={lockedByThemeEditor}
      class={buttonClass(false, lockedByThemeEditor)}
      title={lockedByThemeEditor
        ? t("titleBar.theme.disabledWhileEditing")
        : t("titleBar.settingsWithShortcut", formatShortcut(TITLE_BAR_SHORTCUTS.settings))}
      aria-label={t("titleBar.control.settings")}
    >
      <Settings size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
    </button>
  {/if}
{/snippet}

<div class="flex shrink-0 items-center gap-0.5">
  {#each mountedIds as id (id)}
    <!-- A mounted icon that does not show takes back the gap it adds to the row. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class={cn("shrink-0", !iconVisible(id) && "-ms-0.5 w-0")}
      {@attach drag.item(id)}
      onpointerdown={(event) => handlePointerDown(event, id)}
    >
      {@render icon(id)}
    </div>
  {/each}

  {#if overflowControls.length > 0}
    <div class="relative">
      <button
        type="button"
        onclick={toggleOverflow}
        class={buttonClass(false)}
        aria-label={t("titleBar.control.more")}
        data-app-tooltip-disabled="true"
      >
        <MoreHorizontal size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
      </button>
      {#if showOverflow}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="fixed inset-0 z-40"
          onclick={() => { showOverflow = false; }}
          onkeydown={(event) => { if (event.key === "Escape") showOverflow = false; }}
        ></div>
        <div class="surface-floating surface-floating-body absolute right-0 top-9 z-50 w-floating-sm">
          {#each overflowControls as control (control.id)}
            <button type="button" onclick={() => onActivateOverflow(control.id)} disabled={control.disabled} class="menu-item">
              {control.label}
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</div>
