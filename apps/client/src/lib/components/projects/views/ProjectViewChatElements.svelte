<script lang="ts">
  import { onMount, untrack } from "svelte";
  import ChatChannelPickerPanel from "$lib/components/chat/channels/ChatChannelPickerPanel.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getChatSidebarOrder } from "$lib/stores/chat/sidebar-order.svelte";
  import { openPlaceInTab } from "$lib/stores/place-opener";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import type { OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";
  import type { ProjectViewElementsListProps } from "./project-view-elements-loader";
  import ProjectViewElementsStatus from "./ProjectViewElementsStatus.svelte";

  /** The channels of a project, beside its Chat view in the breadcrumb panel. */
  let {
    view,
    frameStyle,
    rootElement = $bindable(),
    onPick,
    onClose,
    onCreateChannel = undefined,
    onRoomChange,
    onLayoutChange,
    onPointerEnter,
    onPointerLeave,
  }: ProjectViewElementsListProps = $props();

  const CHANNEL_ROW_HEIGHT = 32;
  const CHANNEL_LIST_PADDING = 8;
  const CHANNEL_FOOTER_HEIGHT = 44;

  type ChatLoad = { readonly kind: "loading" } | { readonly kind: "ready" } | { readonly kind: "failed"; readonly message: string };

  const projects = useProjects();
  const chat = useChat();
  const chatSidebarOrder = getChatSidebarOrder();
  const tabs = getWorkspaceTabs();
  const { t } = getLocalization();

  /** A pick or load that ends after the panel closed still needs its view. */
  const shownView = untrack(() => view);

  /** Channels already listed show at once; an empty listing may only mean the project has not been read yet. */
  let chatLoad = $state.raw<ChatLoad>({
    kind: chat.loaded && chat.listedChannelsForProject(shownView.projectId).length > 0 ? "ready" : "loading",
  });

  const channels = $derived(chatSidebarOrder.sortChannels(view.projectId, chat.listedChannelsForProject(view.projectId)));

  onMount(() => { void loadChannels(); });

  $effect(() => {
    void chatLoad;
    const room = {
      rowCount: channels.length,
      rowHeight: CHANNEL_ROW_HEIGHT,
      listPadding: CHANNEL_LIST_PADDING,
      chromeHeight: onCreateChannel ? CHANNEL_FOOTER_HEIGHT : 0,
    };
    untrack(() => {
      onRoomChange(room);
      onLayoutChange();
    });
  });

  async function loadChannels(): Promise<void> {
    if (!chat.loaded) chatLoad = { kind: "loading" };
    try {
      await chat.ensureLoaded();
      if (!chat.loaded) {
        chatLoad = { kind: "failed", message: chat.error ?? t("chatErrors.actions.loadChat") };
        return;
      }
      await chat.ensureProjectChannels([shownView.projectId]);
      chatLoad = { kind: "ready" };
    } catch (error: unknown) {
      console.error("Failed to load channels for the breadcrumb", error);
      chatLoad = { kind: "failed", message: t("chatErrors.actions.loadChat") };
    }
  }

  async function selectChannel(channelId: string): Promise<void> {
    await chat.selectChannel(channelId);
    onPick(shownView);
  }

  function openInNewTab(id: string, intent: OpenInNewTabIntent): void {
    openPlaceInTab("chat", shownView.projectId, { type: "chat-channel", id }, intent);
    if (!intent.background) onClose();
  }
</script>

{#if chatLoad.kind === "ready"}
  <ChatChannelPickerPanel
    bind:rootElement
    {channels}
    orderProjectId={view.projectId}
    selectedChannelId={view.id === projects.activeViewId ? chat.selectedChannelId : null}
    isChannelStarred={(channelId) => chatSidebarOrder.isChannelStarred(channelId)}
    showSearch={false}
    {frameStyle}
    className="fixed"
    zIndexClass="z-81"
    {onLayoutChange}
    {onPointerEnter}
    {onPointerLeave}
    onChannelSelected={(channel) => selectChannel(channel.id)}
    onChannelOpenInNewTab={tabs.canOpenTabs ? (channel, intent) => openInNewTab(channel.id, intent) : undefined}
    {onCreateChannel}
  />
{:else}
  <ProjectViewElementsStatus
    bind:rootElement
    {frameStyle}
    failure={chatLoad.kind === "failed" ? { message: chatLoad.message, retry: () => void loadChannels() } : null}
    {onPointerEnter}
    {onPointerLeave}
  />
{/if}
