<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import RotateCcwClock from "@lucide/svelte/icons/rotate-ccw-clock";
  import Settings from "@lucide/svelte/icons/settings";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import NotificationAvatar from "./NotificationAvatar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { NotificationItem } from "$lib/notifications/model";
  import { openNotificationTarget } from "$lib/notifications/open";
  import { formatNotificationTime } from "$lib/notifications/time";
  import { getNotifications } from "$lib/stores/notifications.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  /**
   * The list of what waits for the person. On desktop the shell that opens it supplies the floating surface around
   * it; on phones it is a page with a larger header and touch-sized rows.
   */
  let {
    onClose,
    mobileLayout = false,
    headerEnd,
  }: {
    onClose: () => void;
    mobileLayout?: boolean;
    /** Controls at the end of the phone header, after Read all. */
    headerEnd?: Snippet;
  } = $props();

  const CLOCK_INTERVAL_MS = 60_000;
  /** Avatar sides, as tall as the title and detail lines beside them. */
  const AVATAR_SIZE = { desktop: 36, mobile: 40 } as const;

  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const notifications = getNotifications();
  const settingsLauncher = getSettingsLauncher();
  let now = $state(Date.now());

  onMount(() => {
    notifications.refresh();
    const timer = setInterval(() => { now = Date.now(); }, CLOCK_INTERVAL_MS);
    return () => clearInterval(timer);
  });

  function open(item: NotificationItem): void {
    notifications.markRead(item);
    onClose();
    openNotificationTarget(item.target);
  }
</script>

{#snippet headerActions()}
  {@const buttonClass = mobileLayout
    ? "flex min-h-12 min-w-12 shrink-0 items-center justify-center rounded-xl transition-colors active:bg-accent disabled:opacity-40"
    : "flex size-7 shrink-0 items-center justify-center rounded text-muted-foreground transition-colors hover:bg-accent hover:text-foreground disabled:pointer-events-none disabled:opacity-40"}
  {@const iconSize = mobileLayout ? 20 : 16}
  <button
    type="button"
    class={buttonClass}
    title={t("notifications.readAll")}
    disabled={notifications.unread === 0}
    onclick={notifications.readAll}
  >
    <CheckCheck size={iconSize} strokeWidth={mobileLayout ? 1.7 : 2} aria-hidden="true" />
  </button>
  <button
    type="button"
    class={buttonClass}
    title={notifications.showRead ? t("notifications.hideRead") : t("notifications.showRead")}
    aria-pressed={notifications.showRead}
    onclick={() => notifications.setShowRead(!notifications.showRead)}
  >
    <span class="relative inline-grid" style:width={`${iconSize}px`} style:height={`${iconSize}px`}>
      <RotateCcwClock size={iconSize} strokeWidth={mobileLayout ? 1.7 : 2} aria-hidden="true" />
      {#if !notifications.showRead}
        <!-- Crossed out like the offline sync icon, with a gap in the surface color so the line reads over the clock. -->
        <svg class="read-off-line" viewBox="0 0 24 24" fill="none" stroke-linecap="round" aria-hidden="true">
          <path d="m2 2 20 20" stroke="var(--notifications-header-surface)" stroke-width="5" />
          <path d="m2 2 20 20" stroke="currentColor" stroke-width={mobileLayout ? 1.7 : 2} />
        </svg>
      {/if}
    </span>
  </button>
  <button
    type="button"
    class={buttonClass}
    title={t("notifications.settings")}
    onclick={() => {
      onClose();
      settingsLauncher.open("notifications");
    }}
  >
    <Settings size={iconSize} strokeWidth={mobileLayout ? 1.7 : 2} aria-hidden="true" />
  </button>
{/snippet}

{#if mobileLayout}
  <!-- Phones name the page at the start of the row, like Quick notes, with its buttons at the end, reaching past the
       header padding so their icons sit at the same inset as the title. -->
  <header class="shrink-0 px-3 pt-2 pb-2 [--notifications-header-surface:var(--cal-bg)]">
    <div class="-mr-2 flex min-h-12 min-w-0 items-center gap-1">
      <h2 class="min-w-0 flex-1 truncate px-1 font-semibold">{t("notifications.title")}</h2>
      {@render headerActions()}
      {@render headerEnd?.()}
    </div>
  </header>
{:else}
  <div class="flex min-h-9 shrink-0 items-center gap-0.5 pt-1 pr-1 pl-3.5 text-panel [--notifications-header-surface:var(--popover)]">
    <h2 class="min-w-0 flex-1 truncate font-medium">{t("notifications.title")}</h2>
    {@render headerActions()}
  </div>
{/if}
<div
  use:scrollEdgeFadeAction
  class={cn(
    "min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain",
    mobileLayout ? "px-1 pb-2 [--notification-badge-ring:var(--cal-bg)]" : "surface-floating-body pt-0 text-panel",
  )}
>
  {#each notifications.items as item (item.key)}
    {@const unread = notifications.isUnread(item)}
    <button type="button" class={cn("menu-item items-start", mobileLayout ? "gap-3 px-3 py-2.5" : "gap-2.5 py-1.5")} onclick={() => open(item)}>
      <NotificationAvatar
        source={item.source}
        person={item.person}
        agent={item.agent}
        project={item.project}
        size={mobileLayout ? AVATAR_SIZE.mobile : AVATAR_SIZE.desktop}
      />
      <span class="min-w-0 flex-1">
        <span class="flex items-baseline gap-2">
          <span class={cn("line-clamp-2 min-w-0 flex-1 my-[0.0625em] leading-snug wrap-break-word", unread ? "font-medium" : "text-muted-foreground")}>
            {item.title}
          </span>
          {#if item.atMs !== null}
            <span class="shrink-0 text-panel-detail text-muted-foreground tabular-nums">
              {formatNotificationTime(t, localization.locale, preferences.calendarTimeFormat, item.atMs, now)}
            </span>
          {/if}
        </span>
        <span class="block truncate text-panel-detail text-muted-foreground">{item.detail}</span>
      </span>
    </button>
  {/each}
  {#if notifications.failed}
    <Notice
      class={cn("py-1.5 text-panel-detail", mobileLayout ? "px-3" : "px-2")}
      message={t("notifications.loadFailed")}
      onRetry={notifications.retry}
      copy={false}
    />
  {:else if notifications.items.length === 0}
    {#if notifications.loading}
      <!-- As tall as the line or row that replaces it, so the panel keeps its height. -->
      <Loading layout="rows" rows={1} />
    {:else}
      <p class={cn("flex min-h-(--panel-row-height) items-center text-muted-foreground", mobileLayout ? "px-3" : "px-2")}>
        {notifications.showRead ? t("notifications.empty") : t("notifications.emptyUnread")}
      </p>
    {/if}
  {/if}
</div>

<style>
  .read-off-line {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
  }
</style>
