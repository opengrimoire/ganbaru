<script lang="ts">
  import { onMount, type Component, type Snippet } from "svelte";
  import AtSign from "@lucide/svelte/icons/at-sign";
  import Bot from "@lucide/svelte/icons/bot";
  import ContactRound from "@lucide/svelte/icons/contact-round";
  import Crown from "@lucide/svelte/icons/crown";
  import DatabaseBackup from "@lucide/svelte/icons/database-backup";
  import Download from "@lucide/svelte/icons/download";
  import GitCompare from "@lucide/svelte/icons/git-compare";
  import Mail from "@lucide/svelte/icons/mail";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import UserRoundCheck from "@lucide/svelte/icons/user-round-check";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { NotificationItem, NotificationSource } from "$lib/notifications/model";
  import { openNotificationTarget } from "$lib/notifications/open";
  import { formatNotificationTime } from "$lib/notifications/time";
  import { getNotifications } from "$lib/stores/notifications.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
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
  const SOURCE_ICONS: Record<NotificationSource, Component<{ class?: string; "aria-hidden"?: "true" }>> = {
    invitation: Mail,
    approval: UserRoundCheck,
    transfer: Crown,
    contactRequest: ContactRound,
    assignment: Bot,
    message: AtSign,
    note: AtSign,
    conflict: GitCompare,
    authority: ShieldAlert,
    backup: DatabaseBackup,
    appUpdate: Download,
  };

  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const notifications = getNotifications();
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

{#if mobileLayout}
  <!-- Phones name the page at the start of the row, like Quick notes, with its buttons at the end, reaching past the
       header padding so their icons sit at the same inset as the title. -->
  <header class="shrink-0 px-3 pt-2 pb-2">
    <div class="-mr-2 flex min-h-12 min-w-0 items-center gap-1">
      <h2 class="min-w-0 flex-1 truncate px-1 font-semibold">{t("notifications.title")}</h2>
      {#if notifications.unread > 0}
        <button type="button" class="row-text-action" onclick={notifications.readAll}>{t("notifications.readAll")}</button>
      {/if}
      {@render headerEnd?.()}
    </div>
  </header>
{:else}
  <div class="flex min-h-9 shrink-0 items-center justify-between gap-2 pt-1 pr-1 pl-3.5 text-panel">
    <h2 class="min-w-0 truncate font-medium">{t("notifications.title")}</h2>
    {#if notifications.unread > 0}
      <button type="button" class="row-text-action" onclick={notifications.readAll}>{t("notifications.readAll")}</button>
    {/if}
  </div>
{/if}
<div
  use:scrollEdgeFadeAction
  class={cn(
    "min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain",
    mobileLayout ? "px-1 pb-2" : "surface-floating-body pt-0 text-panel",
  )}
>
  {#each notifications.items as item (item.key)}
    {@const unread = notifications.isUnread(item)}
    {@const Icon = SOURCE_ICONS[item.source]}
    <button type="button" class={cn("menu-item items-start", mobileLayout ? "gap-3 px-3 py-2.5" : "gap-2 py-1.5")} onclick={() => open(item)}>
      <span class="flex h-lh shrink-0 items-center text-muted-foreground"><Icon class="size-4" aria-hidden="true" /></span>
      <span class="min-w-0 flex-1">
        <span class="flex items-baseline gap-2">
          <span class={cn("line-clamp-2 min-w-0 flex-1 wrap-break-word", unread ? "font-medium" : "text-muted-foreground")}>
            {item.title}
          </span>
          {#if item.atMs !== null}
            <span class="shrink-0 text-panel-detail text-muted-foreground tabular-nums">
              {formatNotificationTime(t, localization.locale, preferences.calendarTimeFormat, item.atMs, now)}
            </span>
          {/if}
        </span>
        {#if item.detail !== null}
          <span class="block truncate text-panel-detail text-muted-foreground">{item.detail}</span>
        {/if}
      </span>
      <span class="flex h-lh w-1.5 shrink-0 items-center">
        {#if unread}
          <span class="size-1.5 rounded-full bg-primary" role="img" aria-label={t("notifications.unread")}></span>
        {/if}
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
      <p class={cn("flex min-h-(--panel-row-height) items-center text-muted-foreground", mobileLayout ? "px-3" : "px-2")}>{t("notifications.empty")}</p>
    {/if}
  {/if}
</div>
