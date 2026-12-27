<script lang="ts">
  import Archive from "@lucide/svelte/icons/archive";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import Hash from "@lucide/svelte/icons/hash";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import CalendarScrollbar from "$lib/components/calendar/CalendarScrollbar.svelte";
  import { chatChannelPickerRows, normalizeChatChannelSearch } from "$lib/chat/channel-search";
  import type { ChatChannelRead } from "$lib/chat/contracts";
  import StarredIconBadge from "$lib/components/ui/StarredIconBadge.svelte";
  import SidebarOrderMenu from "$lib/components/ui/SidebarOrderMenu.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getChatSidebarOrder } from "$lib/stores/chat/sidebar-order.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { cn, type MaybePromise } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { createSidebarOrderDrag } from "$lib/utils/sidebar-order-drag.svelte";
  import { openInNewTabIntent, preventMiddleClickAutoscroll, type OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";

  let {
    rootElement = $bindable<HTMLDivElement | undefined>(),
    channels,
    orderProjectId = null,
    selectedChannelId = null,
    isChannelStarred = () => false,
    frameStyle,
    className = "relative",
    zIndexClass = "",
    iconStrokeWidth = 1.6,
    onChannelSelected,
    onChannelOpenInNewTab = undefined,
    onCreateChannel = undefined,
    onLayoutChange = undefined,
    onPointerEnter = undefined,
    onPointerLeave = undefined,
    showSearch = true,
  }: {
    rootElement?: HTMLDivElement;
    channels: readonly ChatChannelRead[];
    /** Project whose channel order the panel reorders and, beside the search, picks; without one both are off. */
    orderProjectId?: string | null;
    selectedChannelId?: string | null;
    /** Whether a channel is a favorite, which shows a small star after its name. */
    isChannelStarred?: (channelId: string) => boolean;
    frameStyle: string;
    className?: string;
    zIndexClass?: string;
    iconStrokeWidth?: number;
    onChannelSelected: (channel: ChatChannelRead) => MaybePromise<void>;
    /** Opens an active channel in a new workspace tab; rows leave out the gesture without it. */
    onChannelOpenInNewTab?: (channel: ChatChannelRead, intent: OpenInNewTabIntent) => void;
    /** Starts a new channel; without it the panel has no button for one. */
    onCreateChannel?: () => MaybePromise<void>;
    onLayoutChange?: () => void;
    onPointerEnter?: (event: PointerEvent) => void;
    onPointerLeave?: (event: PointerEvent) => void;
    showSearch?: boolean;
  } = $props();

  const { t } = getLocalization();
  const chat = useChat();
  const chatSidebarOrder = getChatSidebarOrder();
  const iconSize = 13;
  let search = $state("");
  let scrollElement = $state<HTMLElement | undefined>();
  const normalizedSearch = $derived(showSearch ? normalizeChatChannelSearch(search) : "");
  /** Every channel picker follows one eye state, so a hover subpanel lists archived channels like its parent. */
  const showArchived = $derived(chat.showArchivedChannelsInPickers && orderProjectId !== null);
  let archivedError = $state<string | null>(null);
  const rows = $derived(chatChannelPickerRows(
    channels,
    orderProjectId ? chat.listedArchivedChannelsForProject(orderProjectId) : [],
    showArchived,
    normalizedSearch,
  ));
  const rowCount = $derived(rows.active.length + rows.archived.length);

  $effect(() => {
    const projectId = orderProjectId;
    archivedError = null;
    if (!showArchived || !projectId) return;
    let cancelled = false;
    chat.loadArchivedChannelsForPicker(projectId).catch((error: unknown) => {
      if (!cancelled) archivedError = chatErrorMessage(error, t("chatErrors.actions.loadArchivedChannels"));
    });
    return () => { cancelled = true; };
  });

  /** Active channels drag by their row in the custom order of the project, outside search; archived ones keep no place. */
  const orderDrag = createSidebarOrderDrag({
    getIds: () => rows.active.map((channel) => channel.id),
    enabled: () => orderProjectId !== null && !normalizedSearch
      && chatSidebarOrder.orderForProject(orderProjectId) === "custom",
    isStarred: (channelId) => isChannelStarred(channelId),
    save: async (orderedIds) => {
      if (orderProjectId) chatSidebarOrder.setCustomSiblingOrder(orderProjectId, orderedIds);
    },
    description: "channels from the channel picker",
  });
  $effect(() => orderDrag.reset);

  /** Route an active channel click to a new tab when the gesture asks for one, else select the channel. */
  function handleActiveChannelClick(event: MouseEvent, channel: ChatChannelRead): void {
    const intent = onChannelOpenInNewTab ? openInNewTabIntent(event) : null;
    if (intent) {
      event.preventDefault();
      onChannelOpenInNewTab?.(channel, intent);
      return;
    }
    if (event.type === "click") void onChannelSelected(channel);
  }

  $effect(() => {
    void rowCount;
    requestAnimationFrame(() => onLayoutChange?.());
  });

  $effect(() => {
    if (!rootElement || !onLayoutChange) return;
    const observer = new ResizeObserver(() => onLayoutChange?.());
    observer.observe(rootElement);
    return () => observer.disconnect();
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={rootElement}
  class={cn(
    "chat-channel-picker-panel surface-floating flex min-h-0 flex-col overflow-hidden",
    className,
    zIndexClass,
  )}
  style={`${frameStyle}; height: auto`}
  data-chat-channel-picker
  onpointerenter={onPointerEnter}
  onpointerleave={onPointerLeave}
>
  {#if showSearch}
  <div class="shrink-0 px-1.5 pt-1.5">
    <div class={cn(
      "field flex items-center gap-1.5 py-0",
      orderProjectId && "pr-1",
    )}>
      <Search size={iconSize} strokeWidth={iconStrokeWidth} class="shrink-0 text-popover-foreground/60" />
      <input
        bind:value={search}
        placeholder={t("chat.channels.search")}
        aria-label={t("chat.channels.search")}
        class="field-bare text-popover-foreground"
      />
      {#if orderProjectId}
        {@const projectId = orderProjectId}
        <div class="flex shrink-0 items-center">
          <SidebarOrderMenu
            order={chatSidebarOrder.orderForProject(projectId)}
            override={chatSidebarOrder.orderOverride(projectId)}
            allowGlobal
            label={t("chat.channels.sort")}
            buttonClass="flex shrink-0 items-center justify-center text-popover-foreground/60 hover:bg-accent hover:text-accent-foreground h-6 w-6 rounded"
            activeClass="bg-accent text-accent-foreground"
            {iconSize}
            {iconStrokeWidth}
            menuZIndexClass="z-90"
            onSelect={(order) => chatSidebarOrder.setProjectOrder(projectId, order)}
          />
          <button
            type="button"
            class="flex shrink-0 items-center justify-center text-popover-foreground/60 hover:bg-accent hover:text-accent-foreground h-6 w-6 rounded"
            aria-label={chat.showArchivedChannelsInPickers ? t("chat.channels.hideArchived") : t("chat.channels.showArchived")}
            aria-pressed={chat.showArchivedChannelsInPickers}
            title={chat.showArchivedChannelsInPickers ? t("chat.channels.hideArchived") : t("chat.channels.showArchived")}
            data-chat-channel-archived-toggle
            onclick={() => { chat.showArchivedChannelsInPickers = !chat.showArchivedChannelsInPickers; }}
          >
            {#if chat.showArchivedChannelsInPickers}
              <EyeOff size={iconSize} strokeWidth={iconStrokeWidth} />
            {:else}
              <Eye size={iconSize} strokeWidth={iconStrokeWidth} />
            {/if}
          </button>
        </div>
      {/if}
    </div>
  </div>
  {/if}

  <div class="relative flex min-h-0 flex-auto flex-col">
    <div bind:this={scrollElement} use:scrollEdgeFadeAction class="hide-scrollbar min-h-0 flex-auto overflow-y-auto surface-floating-body">
      {#if archivedError}
        <Notice class="px-3 py-2" message={archivedError} />
      {/if}
      {#if rowCount === 0}
        <p class="px-3 py-2 text-panel-detail text-popover-foreground/60">
          {normalizedSearch ? t("chat.channels.noResults") : t("chat.channels.empty")}
        </p>
      {:else}
        <div class="grid">
          {#each rows.active as channel (channel.id)}
            <button
              type="button"
              class={cn(
                "menu-item gap-2 text-popover-foreground",
                selectedChannelId === channel.id && "font-medium",
              )}
              aria-current={selectedChannelId === channel.id ? "page" : undefined}
              data-chat-channel-option={channel.id}
              {@attach orderDrag.item(channel.id)}
              onpointerdown={(event) => orderDrag.pointerDown(event, channel.id)}
              onmousedown={preventMiddleClickAutoscroll}
              onclick={(event) => handleActiveChannelClick(event, channel)}
              onauxclick={(event) => handleActiveChannelClick(event, channel)}
            >
              <StarredIconBadge starred={isChannelStarred(channel.id)}><Hash size={iconSize} strokeWidth={iconStrokeWidth} /></StarredIconBadge>
              <span class="min-w-0 flex-1 truncate">{channel.name}</span>
            </button>
          {/each}
          {#each rows.archived as channel (channel.id)}
            <button
              type="button"
              class={cn(
                "menu-item gap-2 text-popover-foreground",
                selectedChannelId === channel.id && "font-medium",
              )}
              aria-current={selectedChannelId === channel.id ? "page" : undefined}
              data-chat-channel-option={channel.id}
              data-chat-channel-archived
              onclick={() => { void onChannelSelected(channel); }}
            >
              <Hash size={iconSize} strokeWidth={iconStrokeWidth} class="shrink-0" />
              <span class="min-w-0 flex-1 truncate">{channel.name}</span>
              <span role="img" aria-label={t("chat.channels.archivedChannel")} title={t("chat.channels.archivedChannel")} class="inline-flex shrink-0 text-popover-foreground/60">
                <Archive size={iconSize} strokeWidth={iconStrokeWidth} aria-hidden="true" />
              </span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
    <CalendarScrollbar scrollContainer={scrollElement} stickyTop={4} stickyBottom={4} wheelPassthrough />
  </div>

  {#if onCreateChannel}
    <div class="relative z-10 shrink-0 bg-popover p-1.5">
      <div class="pointer-events-none absolute left-1.5 right-1.5 top-0 border-t border-border/70"></div>
      <button
        type="button"
        class="menu-item justify-center gap-1.5 text-popover-foreground"
        onclick={() => { void onCreateChannel?.(); }}
      >
        <Plus size={iconSize} strokeWidth={iconStrokeWidth} />
        <span>{t("chat.channels.createTitle")}</span>
      </button>
    </div>
  {/if}
</div>

<style>
  .chat-channel-picker-panel {
    --cal-scrollbar-thumb: color-mix(in srgb, var(--popover-foreground) 18%, var(--popover));
    --cal-scrollbar-thumb-hover: color-mix(in srgb, var(--popover-foreground) 36%, var(--popover));
  }
</style>
