<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import ChatChannelPickerPanel from "$lib/components/chat/channels/ChatChannelPickerPanel.svelte";
  import NotesHierarchyPickerPanel from "$lib/components/notes/navigation/NotesHierarchyPickerPanel.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    NOTES_HIERARCHY_PANEL_LIST_PADDING,
    NOTES_HIERARCHY_PANEL_ROW_HEIGHT,
    notesHierarchyPanelChromeHeight,
  } from "$lib/notes/navigation/hierarchy-menu";
  import {
    projectPickerBridgeFrameStyle,
    projectPickerPanelFrameStyle,
    projectPickerSubpanelGeometry,
  } from "$lib/projects/picker-panels";
  import type { ProjectView } from "$lib/projects/types";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getChatSidebarOrder } from "$lib/stores/chat/sidebar-order.svelte";
  import { useNotesWorkspace } from "$lib/stores/notes.svelte";
  import { openPlaceInTab } from "$lib/stores/place-opener";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import type { ProjectContentPlace } from "$lib/workspace-tabs/model";
  import type { OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";

  /**
   * What a Notes or Chat view holds, beside its row in the breadcrumb panel of a project's views: the project's pages
   * and folders, or its channels. A pick opens in the view, which the host then shows.
   */
  let {
    view,
    anchor,
    sourcePanel,
    rootElement = $bindable(),
    onPick,
    onClose,
    onBack,
    onCreateChannel = undefined,
    onPointerEnter,
    onPointerLeave,
  }: {
    view: ProjectView;
    /** The view's row, which this panel opens beside. */
    anchor: HTMLElement;
    sourcePanel: HTMLElement;
    /** The panel's surface; it and the bridge to the row sit in a wrapper the host reaches with `closest`. */
    rootElement?: HTMLDivElement;
    /** Shows the view, whose store already holds the picked page or channel. */
    onPick: (view: ProjectView) => void;
    /** Closes the whole breadcrumb panel. */
    onClose: () => void;
    /** Closes this panel and returns to the view's row. */
    onBack: () => void;
    /** Starts a new channel; without it the channels carry no button for one. */
    onCreateChannel?: () => void;
    onPointerEnter: () => void;
    onPointerLeave: (event: PointerEvent) => void;
  } = $props();

  type ChatLoad = { readonly kind: "loading" } | { readonly kind: "ready" } | { readonly kind: "failed"; readonly message: string };

  const PANEL_GAP = 4;
  const VIEWPORT_MARGIN = 8;
  const CHANNEL_LIST_PADDING = 8;
  const CHANNEL_FOOTER_HEIGHT = 44;

  const projects = useProjects();
  const chat = useChat();
  const chatSidebarOrder = getChatSidebarOrder();
  const notes = useNotesWorkspace();
  const tabs = getWorkspaceTabs();
  const { t } = getLocalization();

  /** The host mounts one panel per view; a pick or load that ends after the panel closed still needs its view. */
  const shownView = untrack(() => view);

  let frameStyle = $state("");
  let bridgeStyle = $state("");
  let notesItemCount = $state(0);
  /** Channels already listed show at once; an empty listing may only mean the project has not been read yet. */
  let chatLoad = $state.raw<ChatLoad>({
    kind: chat.loaded && chat.listedChannelsForProject(shownView.projectId).length > 0 ? "ready" : "loading",
  });
  /** Set once the panel is gone, when a layout pass still queued has no row to measure. */
  let closed = false;

  const showsNotes = $derived(view.viewType === "notes");
  const channels = $derived(showsNotes
    ? []
    : chatSidebarOrder.sortChannels(view.projectId, chat.listedChannelsForProject(view.projectId)));

  onDestroy(() => { closed = true; });

  onMount(() => {
    if (showsNotes) {
      // The hierarchy panel shows the store's own loading and failed states.
      notes.ensureLoaded().catch((error: unknown) => console.error("Failed to load notes for the breadcrumb", error));
    } else {
      void loadChannels();
    }
    window.addEventListener("resize", updateGeometry);
    return () => window.removeEventListener("resize", updateGeometry);
  });

  $effect(() => {
    void [anchor, chatLoad, channels.length, notesItemCount];
    updateGeometry();
    void tick().then(updateGeometry);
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

  function updateGeometry(): void {
    if (closed) return;
    const geometry = projectPickerSubpanelGeometry({
      anchorRect: anchor.getBoundingClientRect(),
      panelRect: sourcePanel.getBoundingClientRect(),
      bounds: {
        left: VIEWPORT_MARGIN,
        right: window.innerWidth - VIEWPORT_MARGIN,
        top: VIEWPORT_MARGIN,
        bottom: window.innerHeight - VIEWPORT_MARGIN,
      },
      gap: PANEL_GAP,
      footerHeight: showsNotes
        ? notesHierarchyPanelChromeHeight({ kind: "root" }, false)
        : onCreateChannel ? CHANNEL_FOOTER_HEIGHT : 0,
      panelHeight: rootElement?.getBoundingClientRect().height || undefined,
      projectCount: Math.max(1, showsNotes ? notesItemCount : channels.length),
      visibleRows: null,
      listPadding: showsNotes ? NOTES_HIERARCHY_PANEL_LIST_PADDING : CHANNEL_LIST_PADDING,
      rowHeight: NOTES_HIERARCHY_PANEL_ROW_HEIGHT,
    });
    frameStyle = projectPickerPanelFrameStyle(geometry.panel);
    bridgeStyle = projectPickerBridgeFrameStyle(geometry.bridge);
  }

  function openInNewTab(place: ProjectContentPlace, intent: OpenInNewTabIntent): void {
    openPlaceInTab(showsNotes ? "notes" : "chat", view.projectId, place, intent);
    if (!intent.background) onClose();
  }

  async function selectChannel(channelId: string): Promise<void> {
    await chat.selectChannel(channelId);
    onPick(shownView);
  }

  /** Escape and the left arrow go back to the row, except while a name is being typed. */
  function handleKeydown(event: KeyboardEvent): void {
    if (event.defaultPrevented || event.target instanceof HTMLInputElement) return;
    if (event.key !== "Escape" && event.key !== "ArrowLeft") return;
    event.preventDefault();
    event.stopPropagation();
    onBack();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="contents" data-app-shortcuts="ignore" data-project-view-elements={view.id} onkeydown={handleKeydown}>
  <div
    aria-hidden="true"
    class="fixed z-81 bg-transparent"
    style={bridgeStyle}
    onpointerenter={onPointerEnter}
    onpointerleave={onPointerLeave}
  ></div>
  {#if showsNotes}
    <NotesHierarchyPickerPanel
      bind:rootElement
      projectId={view.projectId}
      {frameStyle}
      showSearch={false}
      onPageSelected={() => onPick(shownView)}
      onPageOpenInNewTab={tabs.canOpenTabs ? (id, intent) => openInNewTab({ type: "notes-page", id }, intent) : undefined}
      onItemCountChange={(count) => { notesItemCount = count; }}
      onLayoutChange={updateGeometry}
      {onPointerEnter}
      {onPointerLeave}
    />
  {:else if chatLoad.kind === "ready"}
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
      onLayoutChange={updateGeometry}
      {onPointerEnter}
      {onPointerLeave}
      onChannelSelected={(channel) => selectChannel(channel.id)}
      onChannelOpenInNewTab={tabs.canOpenTabs ? (channel, intent) => openInNewTab({ type: "chat-channel", id: channel.id }, intent) : undefined}
      {onCreateChannel}
    />
  {:else}
    <div
      bind:this={rootElement}
      class="surface-floating fixed z-81 flex flex-col overflow-hidden"
      style={`${frameStyle}; height: auto`}
      onpointerenter={onPointerEnter}
      onpointerleave={onPointerLeave}
    >
      <div class="surface-floating-body min-h-0 overflow-y-auto">
        {#if chatLoad.kind === "loading"}
          <Loading layout="rows" rows={3} />
        {:else}
          <Notice class="px-3 py-2" message={chatLoad.message} onRetry={loadChannels} />
        {/if}
      </div>
    </div>
  {/if}
</div>
