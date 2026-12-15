<script lang="ts" module>
  /** What the sync trigger shows, for a host that offers sync from its own menu instead of the trigger. */
  export interface SyncTriggerSummary {
    label: string;
    /** Sync is halted or reaches no other device. */
    offline: boolean;
    warning: boolean;
  }
</script>

<script lang="ts">
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RefreshCwOff from "@lucide/svelte/icons/refresh-cw-off";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { onMount, type Component } from "svelte";
  import {
    readPairingStatus,
    readSuggestedDeviceName,
    type PairingStatus,
  } from "$lib/api/sync-devices";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    beginLazyComponentLoad,
    lazyLoadCanStart,
    rejectLazyComponentLoad,
    resolveLazyComponentLoad,
    type LazyComponentLoadState,
  } from "$lib/lazy-component-loader";
  import { mobileBottomBarPanelGeometry, mobileTopBarPanelGeometry } from "$lib/mobile/layout";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import { getSyncServerStatus } from "$lib/api/sync";
  import { networkAccessOpen, syncHalt } from "$lib/sync/halt";
  import { getSyncAuthorityState } from "$lib/stores/sync-authority.svelte";
  import { syncCannotReachDevices, syncVersionHeadline, syncWarnings } from "$lib/sync/status";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  interface DevicesPanelProps {
    platform: "desktop" | "android";
    presentation: "control";
    initialStatus?: PairingStatus | null;
    onActivated?: () => void;
    onStatusChange?: (status: PairingStatus) => void;
    onOpenDataSettings?: () => void;
  }

  interface MobileAddDeviceProps {
    initialStatus?: PairingStatus | null;
    bootstrapReplicaOnEnroll?: boolean;
    onComplete: () => void | Promise<void>;
  }

  let {
    platform,
    presentation,
    onOpened,
    showTrigger = true,
    summary = $bindable(),
    open = $bindable(false),
  }: {
    platform: "desktop" | "android";
    presentation: "desktop" | "mobile";
    onOpened?: () => void;
    /** Whether the control shows its own trigger; without it the host opens the panel with `openFrom`. */
    showTrigger?: boolean;
    summary?: SyncTriggerSummary;
    /** Whether the devices panel is open, which a host without the trigger can mark on its own button. */
    open?: boolean;
  } = $props();

  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();
  const settingsLauncher = getSettingsLauncher();
  const sync = getSync();
  /** Whether the sync control lists a warning, which the trigger marks. */
  const hasWarnings = $derived(syncWarnings(t, sync.status).length > 0);
  let status = $state<PairingStatus | null>(null);
  /** Whether the vault syncs through a server, read only while local network access is closed, the one case it decides. */
  let hasServer = $state(false);
  /** This computer's local network access, where the platform asks for it. */
  const networkAccess = $derived(
    platform === "desktop" && __GANBARU_BUILD_PLATFORM__ === "linux" ? status?.networkAccess?.state ?? null : null,
  );
  const halt = $derived(syncHalt({
    syncing: status !== null && (status.enrolled || status.serverSync) && sync.status.state !== "off",
    paused: sync.status.paused,
    networkAccess,
    hasServer,
  }));
  /** Sync runs but reaches no other device, such as with Wi-Fi off; unlike a halt, it does not dim the panel. */
  const unreachable = $derived(halt === null && status !== null && syncCannotReachDevices(sync.status));
  const TriggerIcon = $derived(halt || unreachable ? RefreshCwOff : RefreshCw);
  const triggerLabel = $derived(
    syncVersionHeadline(t, sync.status)
      ?? (halt ? t(`sync.halted.${halt}`) : unreachable ? t("sync.halted.unreachable") : t("syncDevices.heading")),
  );

  let panelLoad = $state.raw<LazyComponentLoadState<"panel", Component<DevicesPanelProps>> | null>(null);
  let mobileAddDeviceLoad = $state.raw<LazyComponentLoadState<"addDevice", Component<MobileAddDeviceProps>> | null>(null);
  const DevicesPanel = $derived(panelLoad?.status === "ready" ? panelLoad.component : null);
  const panelLoadError = $derived(panelLoad?.status === "failed" ? t("syncDevices.unknownError") : null);
  const MobileAddDeviceScreen = $derived(mobileAddDeviceLoad?.status === "ready" ? mobileAddDeviceLoad.component : null);
  const mobileAddDeviceLoadError = $derived(
    mobileAddDeviceLoad?.status === "failed" ? t("syncDevices.unknownError") : null,
  );
  let triggerElement = $state<HTMLButtonElement | null>(null);
  /** Where a host without the trigger asked to open the panel from. */
  let hostAnchor: HTMLElement | null = null;
  /** Which side of the anchor the mobile panel opens on: below a top-bar trigger, above a bottom-bar one. */
  let anchorSide: "below" | "above" = "below";

  function anchorElement(): HTMLElement | null {
    return showTrigger ? triggerElement : hostAnchor;
  }

  /** Open the panel on `side` of `anchor`, for a host that offers sync from its own control. */
  export function openFrom(anchor: HTMLElement, side: "below" | "above" = "below"): void {
    hostAnchor = anchor;
    anchorSide = side;
    openPanel();
  }

  $effect(() => {
    summary = { label: triggerLabel, offline: halt !== null || unreachable, warning: hasWarnings };
  });
  let mobilePanelStyle = $state("");

  const mobileAddDevice = $derived(
    open && presentation === "mobile" && status?.enrolled !== true,
  );

  async function refreshStatus(): Promise<PairingStatus | null> {
    try {
      const next = await readPairingStatus();
      status = next;
      if (next.networkAccess && !networkAccessOpen(next.networkAccess.state)) hasServer = await readHasServer();
      if (open && presentation === "mobile") {
        if (next.enrolled) void loadPanel();
        else void loadMobileAddDeviceScreen();
      }
      return next;
    } catch (error) {
      console.warn("Failed to read sync device status:", error);
      return null;
    }
  }

  async function readHasServer(): Promise<boolean> {
    try {
      return (await getSyncServerStatus()) !== null;
    } catch (error) {
      console.warn("Failed to read the sync server:", error);
      return hasServer;
    }
  }

  async function loadPanel(): Promise<void> {
    if (!lazyLoadCanStart(panelLoad, true)) return;
    const loading = beginLazyComponentLoad(panelLoad, "panel");
    panelLoad = loading;
    try {
      const module = await import("./SyncDevicesPanel.svelte");
      panelLoad = resolveLazyComponentLoad(panelLoad, "panel", loading.requestId, module.default);
    } catch (error) {
      panelLoad = rejectLazyComponentLoad(panelLoad, "panel", loading.requestId, error);
      console.error("Failed to load sync device controls:", error);
    }
  }

  async function loadMobileAddDeviceScreen(): Promise<void> {
    if (!lazyLoadCanStart(mobileAddDeviceLoad, true)) return;
    const loading = beginLazyComponentLoad(mobileAddDeviceLoad, "addDevice");
    mobileAddDeviceLoad = loading;
    try {
      const module = await import("$lib/components/mobile/MobileAddDeviceOnboarding.svelte");
      mobileAddDeviceLoad = resolveLazyComponentLoad(mobileAddDeviceLoad, "addDevice", loading.requestId, module.default);
    } catch (error) {
      mobileAddDeviceLoad = rejectLazyComponentLoad(mobileAddDeviceLoad, "addDevice", loading.requestId, error);
      console.error("Failed to load the add device screen:", error);
    }
  }

  function rootPixelValue(property: string): number {
    const value = Number.parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue(property),
    );
    return Number.isFinite(value) ? Math.max(0, value) : 0;
  }

  function updateMobilePanelPosition(): void {
    const anchor = anchorElement();
    if (presentation !== "mobile" || !anchor) return;
    const triggerRect = anchor.getBoundingClientRect();
    const visualViewport = window.visualViewport;
    const viewportOffsetLeft = visualViewport?.offsetLeft ?? 0;
    const viewportOffsetTop = visualViewport?.offsetTop ?? 0;
    const viewportWidth = visualViewport?.width ?? window.innerWidth;
    const viewportHeight = visualViewport?.height ?? window.innerHeight;
    const safeAreaLeft = rootPixelValue("--safe-area-left");
    const safeAreaRight = rootPixelValue("--safe-area-right");
    const safeAreaTop = rootPixelValue("--safe-area-top");
    const safeAreaBottom = rootPixelValue("--safe-area-bottom");
    const frame = {
      anchorLeft: triggerRect.left,
      anchorWidth: triggerRect.width,
      desiredWidth: FLOATING_WIDTH.sm,
      desiredHeight: viewportHeight,
      viewportLeft: viewportOffsetLeft + safeAreaLeft,
      viewportWidth: Math.max(0, viewportWidth - safeAreaLeft - safeAreaRight),
      viewportTop: viewportOffsetTop + safeAreaTop,
      viewportHeight: Math.max(0, viewportHeight - safeAreaTop - safeAreaBottom),
    };
    if (!showTrigger && anchorSide === "above") {
      const above = mobileBottomBarPanelGeometry({ ...frame, anchorTop: triggerRect.top });
      // The panel grows upward from its bottom edge, so a short panel still rests on its trigger.
      mobilePanelStyle = [
        `left:${Math.round(above.left)}px`,
        `top:${Math.round(above.bottom)}px`,
        "transform:translateY(-100%)",
        `width:${Math.round(above.width)}px`,
        `max-height:${Math.round(above.height)}px`,
      ].join(";");
      return;
    }
    const geometry = mobileTopBarPanelGeometry({ ...frame, anchorBottom: triggerRect.bottom });
    mobilePanelStyle = [
      `left:${Math.round(geometry.left)}px`,
      `top:${Math.round(geometry.top)}px`,
      `width:${Math.round(geometry.width)}px`,
      `max-height:${Math.round(geometry.height)}px`,
    ].join(";");
  }

  function openPanel(): void {
    onOpened?.();
    updateMobilePanelPosition();
    open = true;
    if (presentation === "mobile" && status?.enrolled !== true) {
      void loadMobileAddDeviceScreen();
    } else {
      void loadPanel();
    }
    void refreshStatus();
  }

  function closePanel(): void {
    open = false;
  }

  function handleStatusChange(next: PairingStatus): void {
    status = next;
    if (open && presentation === "mobile") {
      if (next.enrolled) void loadPanel();
      else void loadMobileAddDeviceScreen();
    }
  }

  function handleMobileAddDeviceComplete(): void {
    closePanel();
    void refreshStatus();
  }
  function handleActivated(): void {
    closePanel();
    void refreshStatus();
  }

  function openDataSettings(): void {
    closePanel();
    settingsLauncher.open("data");
  }

  $effect(() => sync.subscribe());
  const authorityState = getSyncAuthorityState();
  // Loading the enrolled devices while the vault syncs, not when the panel opens, lets it open with their real names.
  $effect(() => {
    if (sync.status.state !== "off") return authorityState.subscribe();
  });

  onMount(() => {
    void refreshStatus();
    // The panel names this device by its system name; reading it now lets the panel open with it.
    readSuggestedDeviceName().catch((error: unknown) => console.warn("Failed to read the system device name:", error));
    // The closed control needs the status only for its halt and reachability marks. Enrollment changes with the sync
    // status below; local network access on desktop can also change outside the app, so a desktop window rereads it
    // when it regains focus.
    if (platform !== "desktop") return;
    const handleFocus = (): void => {
      if (!open) void refreshStatus();
    };
    window.addEventListener("focus", handleFocus);
    return () => window.removeEventListener("focus", handleFocus);
  });

  /** The sync state and role the status was last read for, so enrolling or leaving rereads it. */
  let statusReadFor: string | null = null;
  $effect(() => {
    const key = `${sync.status.state}:${sync.status.role ?? ""}`;
    if (statusReadFor !== null && statusReadFor !== key && !open) void refreshStatus();
    statusReadFor = key;
  });

  $effect(() => {
    if (!open || presentation !== "mobile") return;
    updateMobilePanelPosition();
    const visualViewport = window.visualViewport;
    window.addEventListener("resize", updateMobilePanelPosition);
    visualViewport?.addEventListener("resize", updateMobilePanelPosition);
    visualViewport?.addEventListener("scroll", updateMobilePanelPosition);
    return () => {
      window.removeEventListener("resize", updateMobilePanelPosition);
      visualViewport?.removeEventListener("resize", updateMobilePanelPosition);
      visualViewport?.removeEventListener("scroll", updateMobilePanelPosition);
    };
  });

  $effect(() => {
    if (!mobileAddDevice) return;
    return mobileBackStack.activate({ handle: closePanel });
  });
</script>

<div class={cn(showTrigger ? "relative shrink-0" : "contents", showTrigger && presentation === "mobile" && "h-full min-w-0")}>
  {#if showTrigger}
  <button
    bind:this={triggerElement}
    type="button"
    data-sync-devices-trigger
    class={cn(
      "group relative flex items-center justify-center text-muted-foreground transition-colors",
      presentation === "desktop"
        ? "size-7 rounded-lg hover:bg-sidebar-accent"
        : "h-full w-full min-w-0",
      open && (presentation === "desktop" ? "bg-sidebar-accent text-foreground" : "text-foreground"),
    )}
    title={triggerLabel}
    aria-label={triggerLabel}
    aria-haspopup="dialog"
    aria-expanded={open}
    onclick={() => { if (open) closePanel(); else openPanel(); }}
  >
    <span class={cn(
      "relative grid place-items-center rounded-full transition-colors",
      presentation === "mobile" ? "h-8 w-8 group-active:bg-accent/70" : "size-full",
      open && presentation === "mobile" && "bg-accent/70",
    )}>
      <TriggerIcon
        size={presentation === "desktop" ? 14 : 19}
        strokeWidth={presentation === "desktop" ? 1.5 : 1.8}
        class={cn(presentation === "desktop" && "text-foreground/68 dark:text-white/76")}
        aria-hidden="true"
      />
      {#if hasWarnings}
        <TriangleAlert
          size={presentation === "desktop" ? 9 : 11}
          strokeWidth={2.4}
          class="pointer-events-none absolute right-1 bottom-1 rounded-full bg-sidebar text-muted-foreground"
          aria-hidden="true"
        />
      {/if}
    </span>
  </button>
  {/if}

  {#if mobileAddDevice}
    <div
      class="fixed inset-0 z-80 bg-background text-foreground"
      role="dialog"
      aria-modal="true"
      aria-label={t("syncDevices.androidOnboardingTitle")}
    >
      {#if MobileAddDeviceScreen}
        <MobileAddDeviceScreen initialStatus={status} onComplete={handleMobileAddDeviceComplete} />
      {:else if mobileAddDeviceLoadError}
        <div
          class="mobile-viewport-height flex px-6"
          style="padding-top: var(--safe-area-top); padding-bottom: var(--safe-area-bottom);"
        >
          <Notice
            layout="fill"
            class="text-sm"
            message={mobileAddDeviceLoadError}
            retryLabel={t("syncDevices.retry")}
            onRetry={loadMobileAddDeviceScreen}
            onDismiss={closePanel}
          />
        </div>
      {:else}
        <div
          class="mobile-viewport-height grid place-items-center"
          style="padding-top: var(--safe-area-top); padding-bottom: var(--safe-area-bottom);"
          role="status"
          aria-label={t("common.loading")}
        >
          <svg viewBox="0 0 48 48" class="ganbaru-loading-ring size-12 text-foreground" aria-hidden="true">
            <circle class="ganbaru-loading-ring-stroke" cx="24" cy="24" r="18" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" />
          </svg>
        </div>
      {/if}
    </div>
  {:else if open}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="fixed inset-0 z-40"
      onclick={closePanel}
      onkeydown={(event) => { if (event.key === "Escape") closePanel(); }}
    ></div>
    <div
      role="dialog"
      aria-label={t("syncDevices.heading")}
      class={cn(
        "z-50 flex flex-col overflow-hidden",
        (DevicesPanel || panelLoadError) && "surface-floating",
        presentation === "desktop"
          ? "absolute right-0 top-9 max-h-[calc(100vh-3rem)] w-floating-sm"
          : "fixed",
      )}
      style={presentation === "mobile" ? mobilePanelStyle : undefined}
    >
      <div use:scrollEdgeFadeAction class="min-h-0 flex-1 overflow-x-hidden overflow-y-auto surface-floating-body text-panel">
        {#if DevicesPanel}
          <DevicesPanel
            {platform}
            presentation="control"
            initialStatus={status}
            onStatusChange={handleStatusChange}
            onActivated={handleActivated}
            onOpenDataSettings={openDataSettings}
          />
        {:else if panelLoadError}
          <Notice
            class="px-2 py-1.5 text-panel-detail"
            message={panelLoadError}
            retryLabel={t("syncDevices.retry")}
            onRetry={loadPanel}
          />
        {:else}
          <Loading layout="fill" />
        {/if}
      </div>
    </div>
  {/if}
</div>
