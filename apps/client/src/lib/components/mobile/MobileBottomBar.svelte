<script lang="ts" module>
  /** Where the phone's bottom bar can take the person: the Calendar and Projects sections, or a tool page. */
  export type MobileBarDestination = "calendar" | "projects" | "quickNotes" | "music" | "settings";
</script>

<script lang="ts">
  import type { Component } from "svelte";
  import Music from "@lucide/svelte/icons/eighth-notes";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RefreshCwOff from "@lucide/svelte/icons/refresh-cw-off";
  import Settings from "@lucide/svelte/icons/settings";
  import StickyNote from "@lucide/svelte/icons/sticky-note";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import PomodoroProgressRing from "$lib/components/pomodoro/PomodoroProgressRing.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { mobileBottomBarPanelGeometry } from "$lib/mobile/layout";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { workspaceTabKindIcon } from "$lib/workspace-tabs/presentation";
  import type { SyncTriggerSummary } from "$lib/components/sync/devices/SyncDevicesControl.svelte";

  type PomodoroMenuComponent = typeof import("$lib/components/pomodoro/PomodoroMenuContent.svelte").default;
  type SyncDevicesControlComponent = typeof import("$lib/components/sync/devices/SyncDevicesControl.svelte").default;

  /**
   * The phone's icon bar along the bottom edge: the Calendar and Projects sections, the Pomodoro and Sync panels that
   * open above it, and the Quick notes, Music, and Settings pages.
   */
  let {
    current,
    visible,
    pomodoroTime,
    pomodoroActive,
    pomodoroRemainingSeconds,
    pomodoroTotalSeconds,
    pomodoroPaused,
    pomodoroPausedPulseAmount,
    pomodoroOpen,
    PomodoroMenuSurface,
    SyncDevicesControlSurface,
    pagesDisabled,
    musicVisible,
    onSelect,
    onTogglePomodoro,
    onClosePomodoro,
  }: {
    /** The destination on screen, which the bar marks. */
    current: MobileBarDestination;
    /** Whether the bar shows; the keyboard hides it while its panels stay mounted. */
    visible: boolean;
    pomodoroTime: string;
    pomodoroActive: boolean;
    pomodoroRemainingSeconds: number;
    pomodoroTotalSeconds: number;
    pomodoroPaused: boolean;
    pomodoroPausedPulseAmount: number;
    pomodoroOpen: boolean;
    PomodoroMenuSurface: PomodoroMenuComponent;
    SyncDevicesControlSurface: SyncDevicesControlComponent;
    /** Whether the Quick notes and Music pages wait for the database. */
    pagesDisabled: boolean;
    musicVisible: boolean;
    onSelect: (destination: MobileBarDestination) => void;
    onTogglePomodoro: () => void;
    onClosePomodoro: () => void;
  } = $props();

  const { t } = getLocalization();
  const itemClass = "group flex h-full min-w-0 flex-1 items-center justify-center transition-colors disabled:opacity-40";
  /** A round mark behind each icon, filled while its destination or panel shows. */
  const indicatorClass = "relative grid size-10 place-items-center rounded-full transition-colors";
  /** Matches the top bar's icons, so both bars read at one size. */
  const ICON_SIZE = 19;

  let pomodoroButton = $state<HTMLButtonElement | null>(null);
  let syncButton = $state<HTMLButtonElement | null>(null);
  let syncControl = $state<{ openFrom(anchor: HTMLElement, side: "below" | "above"): void } | null>(null);
  let syncSummary = $state<SyncTriggerSummary | undefined>();
  let syncOpen = $state(false);
  /** An open panel takes the mark from the destination behind it, since it is what the person sees. */
  const panelOpen = $derived(pomodoroOpen || syncOpen);
  let pomodoroMenuStyle = $state("");

  const CalendarIcon = workspaceTabKindIcon("calendar");
  const ProjectsIcon = workspaceTabKindIcon("projects");
  const SyncIcon = $derived(syncSummary?.offline ? RefreshCwOff : RefreshCw);

  function rootPixelValue(property: string): number {
    const value = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(property));
    return Number.isFinite(value) ? Math.max(0, value) : 0;
  }

  function updatePomodoroMenuPosition(): void {
    if (!pomodoroButton) return;
    const triggerRect = pomodoroButton.getBoundingClientRect();
    const visualViewport = window.visualViewport;
    const safeAreaLeft = rootPixelValue("--safe-area-left");
    const safeAreaRight = rootPixelValue("--safe-area-right");
    const safeAreaTop = rootPixelValue("--safe-area-top");
    const viewportHeight = visualViewport?.height ?? window.innerHeight;
    const geometry = mobileBottomBarPanelGeometry({
      anchorLeft: triggerRect.left,
      anchorWidth: triggerRect.width,
      anchorTop: triggerRect.top,
      desiredWidth: FLOATING_WIDTH.sm,
      desiredHeight: viewportHeight,
      viewportLeft: (visualViewport?.offsetLeft ?? 0) + safeAreaLeft,
      viewportWidth: Math.max(0, (visualViewport?.width ?? window.innerWidth) - safeAreaLeft - safeAreaRight),
      viewportTop: (visualViewport?.offsetTop ?? 0) + safeAreaTop,
      viewportHeight: Math.max(0, viewportHeight - safeAreaTop),
    });
    // The panel grows upward from its bottom edge, so a short menu still rests on the bar.
    pomodoroMenuStyle = [
      `left:${Math.round(geometry.left)}px`,
      `top:${Math.round(geometry.bottom)}px`,
      "transform:translateY(-100%)",
      `width:${Math.round(geometry.width)}px`,
      `max-height:${Math.round(geometry.height)}px`,
    ].join(";");
  }

  function togglePomodoro(): void {
    if (!pomodoroOpen) updatePomodoroMenuPosition();
    onTogglePomodoro();
  }

  function openSync(): void {
    onClosePomodoro();
    if (syncButton) syncControl?.openFrom(syncButton, "above");
  }

  $effect(() => {
    if (!pomodoroOpen) return;
    updatePomodoroMenuPosition();
    const visualViewport = window.visualViewport;
    window.addEventListener("resize", updatePomodoroMenuPosition);
    visualViewport?.addEventListener("resize", updatePomodoroMenuPosition);
    visualViewport?.addEventListener("scroll", updatePomodoroMenuPosition);
    return () => {
      window.removeEventListener("resize", updatePomodoroMenuPosition);
      visualViewport?.removeEventListener("resize", updatePomodoroMenuPosition);
      visualViewport?.removeEventListener("scroll", updatePomodoroMenuPosition);
    };
  });
</script>

{#snippet destination(target: MobileBarDestination, label: string, Icon: Component<{ size?: number; strokeWidth?: number }>, disabled = false)}
  {@const selected = current === target && !panelOpen}
  <button
    type="button"
    class={cn(itemClass, selected ? "text-foreground" : "text-muted-foreground")}
    aria-label={label}
    aria-current={current === target ? "page" : undefined}
    {disabled}
    onclick={() => onSelect(target)}
    data-mobile-bar-item={target}
  >
    <span
      class={cn(indicatorClass, selected ? "bg-accent" : "group-active:bg-accent/60")}
      data-mobile-navigation-indicator={selected || undefined}
    >
      <Icon size={ICON_SIZE} strokeWidth={selected ? 2 : 1.7} />
    </span>
  </button>
{/snippet}

<nav
  aria-label={t("mobile.primaryNavigation")}
  class={cn("mobile-primary-navigation h-(--mobile-bottom-nav-h) shrink-0 items-center border-t border-sidebar-border px-1 text-foreground", visible ? "flex" : "hidden")}
  style="background-color: var(--cal-bg);"
>
  {@render destination("calendar", t("titleBar.tab.calendar"), CalendarIcon)}
  <button
    bind:this={pomodoroButton}
    type="button"
    class={cn(itemClass, pomodoroOpen || pomodoroActive ? "text-foreground" : "text-muted-foreground")}
    aria-label={pomodoroActive ? t("titleBar.pomodoro.remaining", pomodoroTime) : t("titleBar.control.pomodoro")}
    aria-haspopup="menu"
    aria-expanded={pomodoroOpen}
    onclick={togglePomodoro}
    data-mobile-pomodoro-trigger
  >
    <span class={cn(indicatorClass, pomodoroOpen ? "bg-accent" : "group-active:bg-accent/60")}>
      <PomodoroProgressRing
        active={pomodoroActive}
        remainingSeconds={pomodoroRemainingSeconds}
        totalSeconds={pomodoroTotalSeconds}
        paused={pomodoroPaused}
        pausedPulseAmount={pomodoroPausedPulseAmount}
        size={ICON_SIZE}
        trackClass="stroke-muted-foreground/35"
        progressClass="text-foreground/76 stroke-foreground/76"
      />
    </span>
  </button>
  {@render destination("projects", t("titleBar.tab.projects"), ProjectsIcon)}
  {@render destination("quickNotes", t("titleBar.control.quickNotes"), StickyNote, pagesDisabled)}
  {#if musicVisible}
    {@render destination("music", t("titleBar.control.music"), Music, pagesDisabled)}
  {/if}
  <button
    bind:this={syncButton}
    type="button"
    class={cn(itemClass, syncOpen ? "text-foreground" : "text-muted-foreground")}
    aria-label={syncSummary && syncSummary.offline ? `${t("syncDevices.heading")}, ${syncSummary.label}` : t("syncDevices.heading")}
    aria-haspopup="dialog"
    aria-expanded={syncOpen}
    onclick={openSync}
    data-mobile-sync-trigger
  >
    <span class={cn(indicatorClass, syncOpen ? "bg-accent" : "group-active:bg-accent/60")}>
      <SyncIcon size={ICON_SIZE} strokeWidth={syncOpen ? 2 : 1.7} aria-hidden="true" />
      {#if syncSummary?.warning}
        <TriangleAlert
          size={11}
          strokeWidth={2.4}
          class="pointer-events-none absolute right-[calc(50%-0.875rem)] bottom-0.5 rounded-full text-muted-foreground"
          style="background-color: var(--cal-bg);"
          aria-hidden="true"
        />
      {/if}
    </span>
  </button>
  {@render destination("settings", t("titleBar.control.settings"), Settings)}
</nav>

<!-- The Sync panel stays mounted while the keyboard hides the bar, and its layer paints above the pages. -->
<div class="relative z-75">
  <SyncDevicesControlSurface
    bind:this={syncControl}
    bind:summary={syncSummary}
    bind:open={syncOpen}
    platform="android"
    presentation="mobile"
    showTrigger={false}
    onOpened={onClosePomodoro}
  />
</div>

{#if pomodoroOpen}
  <button
    type="button"
    class="fixed inset-0 z-75 h-full w-full bg-transparent"
    aria-label={t("common.close")}
    onclick={onClosePomodoro}
  ></button>
  <div
    role="menu"
    class="surface-floating fixed z-75 flex flex-col overflow-hidden"
    style={pomodoroMenuStyle}
    data-mobile-pomodoro-menu
  >
    <div use:scrollEdgeFadeAction class="surface-floating-body min-h-0 overflow-y-auto">
      <PomodoroMenuSurface
        includeMusic={musicVisible}
        scheduledStart
        onDismiss={onClosePomodoro}
        onOpenMusic={() => onSelect("music")}
      />
    </div>
  </div>
{/if}
