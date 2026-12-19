<script lang="ts">
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import UserRound from "@lucide/svelte/icons/user-round";
  import X from "@lucide/svelte/icons/x";
  import CalendarScrollbar from "$lib/components/calendar/CalendarScrollbar.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { directConversationRows, directConversationStanding } from "$lib/chat/private-conversations";
  import type { ChatDirectConversationTarget } from "$lib/stores/chat.svelte";
  import { getPrivateConversations, privateConversationsView } from "$lib/stores/private-conversations.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  let {
    projectId,
    selectedConversationId = null,
    frameStyle,
    iconStrokeWidth = 1.6,
    onConversationSelected,
    onCreateDirect,
    mobileLayout = false,
    title = undefined,
    onBack = undefined,
    onClose = undefined,
  }: {
    /** The project whose direct messages the switcher lists. */
    projectId: string;
    /** The direct conversation the timeline shows, marked current. */
    selectedConversationId?: string | null;
    frameStyle: string;
    iconStrokeWidth?: number;
    onConversationSelected: (target: ChatDirectConversationTarget) => void;
    /** Starts a new direct message, from the entry that ends the list; without it the list has no such entry. */
    onCreateDirect?: () => void;
    mobileLayout?: boolean;
    title?: string;
    onBack?: () => void;
    onClose?: () => void;
  } = $props();

  const { t, locale } = getLocalization();
  const privateConversations = getPrivateConversations();
  const mobileBackStack = getMobileBackStack();
  const iconSize = $derived(mobileLayout ? 18 : 13);
  let search = $state("");
  let scrollElement = $state<HTMLElement | undefined>();
  const read = $derived(privateConversations.read(projectId));
  const view = $derived(privateConversationsView(read));
  const rows = $derived(view ? directConversationRows(view, t("collaboration.privateChat.unknownPerson"), locale, search) : []);

  $effect(() => {
    privateConversations.ensure(projectId);
  });

  function handleMobileBack(): void {
    if (search.trim()) {
      search = "";
      return;
    }
    onBack?.();
  }

  $effect(() => {
    if (!mobileLayout || !onBack) return;
    return mobileBackStack.activate({ handle: handleMobileBack });
  });
</script>

<div
  class={cn("chat-direct-picker-panel surface-floating relative flex min-h-0 flex-col overflow-hidden", mobileLayout && "h-full rounded-2xl")}
  style={mobileLayout ? frameStyle : `${frameStyle}; height: auto`}
  data-chat-direct-picker
>
  <div class={cn("shrink-0", mobileLayout ? "border-b border-border/70 p-2" : "px-1.5 pt-1.5")}>
    {#if mobileLayout}
      <div class="flex min-h-14 items-center gap-1">
        {#if onBack}
          <button type="button" class="flex min-h-12 min-w-12 items-center justify-center rounded-xl active:bg-accent" aria-label={t("projects.navigator.backToProjects")} onclick={handleMobileBack}>
            <ChevronLeft size={22} strokeWidth={iconStrokeWidth} aria-hidden="true" />
          </button>
        {/if}
        <h2 class="min-w-0 flex-1 truncate px-2 text-base font-semibold">{title ?? t("collaboration.privateChat.section")}</h2>
        {#if onClose}
          <button type="button" data-project-picker-initial-focus="true" class="flex min-h-12 min-w-12 items-center justify-center rounded-xl active:bg-accent" aria-label={t("common.close")} onclick={onClose}>
            <X size={22} strokeWidth={iconStrokeWidth} aria-hidden="true" />
          </button>
        {/if}
      </div>
    {/if}
    <div class={cn("field flex items-center gap-1.5", mobileLayout ? "min-h-12 rounded-xl px-3" : "py-0")}>
      <Search size={iconSize} strokeWidth={iconStrokeWidth} class="shrink-0 text-popover-foreground/60" />
      <input bind:value={search} placeholder={t("collaboration.privateChat.directSearch")} aria-label={t("collaboration.privateChat.directSearch")} class={cn("field-bare text-popover-foreground", mobileLayout && "h-12 text-base")} />
      {#if mobileLayout && search}
        <button type="button" class="flex h-12 w-12 shrink-0 items-center justify-center rounded-xl text-popover-foreground/60 active:bg-accent" aria-label={t("chat.channels.clearSearch")} onclick={() => { search = ""; }}>
          <X size={18} strokeWidth={iconStrokeWidth} aria-hidden="true" />
        </button>
      {/if}
    </div>
  </div>

  <div class="relative flex min-h-0 flex-auto flex-col">
    <div bind:this={scrollElement} use:scrollEdgeFadeAction class={cn("hide-scrollbar min-h-0 flex-auto overflow-y-auto", mobileLayout ? "overscroll-contain px-2 py-2" : "surface-floating-body")}>
      {#if read.phase === "failed"}
        <Notice class="px-3 py-2" message={t("collaboration.privateChat.loadFailed")} onRetry={() => privateConversations.reload(projectId)} retryLabel={t("collaboration.privateChat.retry")} />
      {:else if !view}
        <p class="px-3 py-2 text-panel-detail text-popover-foreground/60" role="status">{t("collaboration.privateChat.loading")}</p>
      {:else if rows.length === 0}
        <p class="px-3 py-2 text-panel-detail text-popover-foreground/60">{search.trim() ? t("collaboration.privateChat.directNoResults") : t("collaboration.privateChat.directNone")}</p>
      {:else}
        <div class="grid">
          {#each rows as row (row.conversation.conversationId)}
            {@const conversationId = row.conversation.conversationId}
            <button
              type="button"
              class={cn("menu-item gap-2 text-popover-foreground", mobileLayout && "min-h-12 rounded-xl px-3 text-sm active:bg-accent", selectedConversationId === conversationId && "font-medium")}
              aria-current={selectedConversationId === conversationId ? "page" : undefined}
              data-chat-direct-option={conversationId}
              onclick={() => onConversationSelected({ conversationId, projectId, title: row.title, standing: directConversationStanding(row) })}
            >
              <UserRound size={iconSize} strokeWidth={iconStrokeWidth} class="shrink-0" />
              <span class="min-w-0 flex-1 truncate">{row.title}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
    {#if !mobileLayout}
      <CalendarScrollbar scrollContainer={scrollElement} stickyTop={4} stickyBottom={4} wheelPassthrough />
    {/if}
  </div>

  {#if onCreateDirect}
    <div class={cn("relative z-10 shrink-0 bg-popover", mobileLayout ? "p-2" : "p-1.5")}>
      <div class="pointer-events-none absolute left-1.5 right-1.5 top-0 border-t border-border/70"></div>
      <button type="button" class={cn("menu-item justify-center gap-1.5 text-popover-foreground", mobileLayout && "min-h-12 rounded-xl text-sm active:bg-accent")} data-chat-direct-create onclick={onCreateDirect}>
        <Plus size={iconSize} strokeWidth={iconStrokeWidth} />
        <span>{t("collaboration.privateChat.openDirect")}</span>
      </button>
    </div>
  {/if}
</div>

<style>
  .chat-direct-picker-panel {
    --cal-scrollbar-thumb: color-mix(in srgb, var(--popover-foreground) 18%, var(--popover));
    --cal-scrollbar-thumb-hover: color-mix(in srgb, var(--popover-foreground) 36%, var(--popover));
  }
</style>
