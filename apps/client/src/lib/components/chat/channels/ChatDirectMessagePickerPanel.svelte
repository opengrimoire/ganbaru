<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import UserRound from "@lucide/svelte/icons/user-round";
  import CalendarScrollbar from "$lib/components/calendar/CalendarScrollbar.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { directConversationRows, directConversationStanding } from "$lib/chat/private-conversations";
  import type { ChatDirectConversationTarget } from "$lib/stores/chat.svelte";
  import { getPrivateConversations, privateConversationsView } from "$lib/stores/private-conversations.svelte";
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
  } = $props();

  const { t, locale } = getLocalization();
  const privateConversations = getPrivateConversations();
  const iconSize = 13;
  let search = $state("");
  let scrollElement = $state<HTMLElement | undefined>();
  const read = $derived(privateConversations.read(projectId));
  const view = $derived(privateConversationsView(read));
  const rows = $derived(view ? directConversationRows(view, t("collaboration.privateChat.unknownPerson"), locale, search) : []);

  $effect(() => {
    privateConversations.ensure(projectId);
  });
</script>

<div
  class="chat-direct-picker-panel surface-floating relative flex min-h-0 flex-col overflow-hidden"
  style={`${frameStyle}; height: auto`}
  data-chat-direct-picker
>
  <div class="shrink-0 px-1.5 pt-1.5">
    <div class="field flex items-center gap-1.5 py-0">
      <Search size={iconSize} strokeWidth={iconStrokeWidth} class="shrink-0 text-popover-foreground/60" />
      <input bind:value={search} placeholder={t("collaboration.privateChat.directSearch")} aria-label={t("collaboration.privateChat.directSearch")} class="field-bare text-popover-foreground" />
    </div>
  </div>

  <div class="relative flex min-h-0 flex-auto flex-col">
    <div bind:this={scrollElement} use:scrollEdgeFadeAction class="hide-scrollbar min-h-0 flex-auto overflow-y-auto surface-floating-body">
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
              class={cn("menu-item gap-2 text-popover-foreground", selectedConversationId === conversationId && "font-medium")}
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
    <CalendarScrollbar scrollContainer={scrollElement} stickyTop={4} stickyBottom={4} wheelPassthrough />
  </div>

  {#if onCreateDirect}
    <div class="relative z-10 shrink-0 bg-popover p-1.5">
      <div class="pointer-events-none absolute left-1.5 right-1.5 top-0 border-t border-border/70"></div>
      <button type="button" class="menu-item justify-center gap-1.5 text-popover-foreground" data-chat-direct-create onclick={onCreateDirect}>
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
