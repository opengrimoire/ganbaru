<script lang="ts">
  import type { Snippet } from "svelte";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import Hash from "@lucide/svelte/icons/hash";
  import Lock from "@lucide/svelte/icons/lock";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import Menu from "@lucide/svelte/icons/menu";
  import UserRound from "@lucide/svelte/icons/user-round";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import type { ChatChannelRead } from "$lib/chat/contracts";
  import { summarizeChannelMembers } from "$lib/chat/agents/channel-members";
  import { canStartPrivateConversation, directConversationReach } from "$lib/chat/private-conversations";
  import {
    COMPACT_IDENTITY_EMOJI_SCALE,
    COMPACT_IDENTITY_ICON_SIZE,
    COMPACT_IDENTITY_ICON_STROKE_WIDTH,
  } from "$lib/icon-sizing";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { projectNavigatorPanelGeometry, type ProjectNavigatorPanelMode } from "$lib/projects/toolbar";
  import { useChatPaneEvents } from "$lib/chat/pane-events";
  import { getPrivateConversations, privateConversationsView } from "$lib/stores/private-conversations.svelte";
  import { useChat, type ChatDirectConversationTarget } from "$lib/stores/chat.svelte";
  import { getChatSidebarOrder } from "$lib/stores/chat/sidebar-order.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { openPlaceInTab } from "$lib/stores/place-opener";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import { cn } from "$lib/utils";
  import type { OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";
  import ChatParticipantAvatar from "$lib/components/chat/identity/ChatParticipantAvatar.svelte";
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import ProjectIcon from "$lib/components/projects/ProjectIcon.svelte";
  import ProjectPickerMobileDialog from "$lib/components/projects/pickers/ProjectPickerMobileDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import WorkspaceBreadcrumbTerminalIcon from "$lib/components/ui/WorkspaceBreadcrumbTerminalIcon.svelte";
  import ChatChannelPickerPanel from "$lib/components/chat/channels/ChatChannelPickerPanel.svelte";
  import ChatDirectMessagePickerPanel from "$lib/components/chat/channels/ChatDirectMessagePickerPanel.svelte";
  import ChatNewDirectPicker from "$lib/components/chat/channels/ChatNewDirectPicker.svelte";
  import ChatProjectNavigator from "$lib/components/chat/channels/ChatProjectNavigator.svelte";
  import { createHoverMenu } from "$lib/utils/menu-aim";
  import { CHAT_OPEN_MEMBERS_EVENT, readChatOpenMembersDetail } from "$lib/components/chat/channels/members-panel-events";
  import { CHAT_OPEN_CHANNEL_NOTES_EVENT, readChatOpenChannelNotesDetail } from "$lib/components/chat/channels/channel-notes-panel-events";
  import ChatTitleEditor from "./ChatTitleEditor.svelte";
  import MobileContextSwitcher from "$lib/components/mobile/MobileContextSwitcher.svelte";
  import { getMobileTopBarLeading } from "$lib/stores/mobile-top-bar.svelte";

  type ChatNavigatorMode = ProjectNavigatorPanelMode | "channels" | "direct";

  let {
    explorerExpanded,
    showRailButton,
    onOpenRail,
    reserveGlobalActions,
    mobilePresentation = false,
    editingTitle = $bindable(false),
    railButtonElement = $bindable(null),
    trailingActions = undefined,
    projectViewSwitcher = undefined,
    projectViews = undefined,
  }: {
    explorerExpanded: boolean;
    showRailButton: boolean;
    onOpenRail: () => void;
    reserveGlobalActions: boolean;
    mobilePresentation?: boolean;
    editingTitle?: boolean;
    /** The rail button, kept for returning focus after the mobile channel list closes. */
    railButtonElement?: HTMLButtonElement | null;
    /** Workspace actions placed at the end of the row, used where they are not overlaid on the header. */
    trailingActions?: Snippet;
    /** Phone switcher between the views of the project that hosts Chat, shown in the mobile action row. */
    projectViewSwitcher?: Snippet;
    /** Desktop strip of the views of the project that hosts Chat, placed before the channel actions. */
    projectViews?: Snippet;
  } = $props();

  const chat = useChat();
  const paneEvents = useChatPaneEvents();
  const chatSidebarOrder = getChatSidebarOrder();
  const projects = useProjects();
  const privateConversations = getPrivateConversations();
  const tabs = getWorkspaceTabs();
  const viewport = getViewport();
  const { t, locale } = getLocalization();
  const identityIconSize = COMPACT_IDENTITY_ICON_SIZE;
  const identityIconStrokeWidth = COMPACT_IDENTITY_ICON_STROKE_WIDTH;
  const toolbarIconButtonClass = $derived(cn("chat-toolbar-icon-button", mobilePresentation && "mobile-chrome-button"));
  const toolbarMembersTriggerClass = $derived(cn("chat-members-trigger", mobilePresentation && "mobile-chrome-button"));
  const identityEmojiScale = COMPACT_IDENTITY_EMOJI_SCALE;
  /** Avatars shown in the header trigger before the count takes over. */
  const MEMBER_STACK_LIMIT = 3;
  const MEMBER_STACK_AVATAR_SIZE = 18;
  type ChatChannelMembersPanelComponent =
    typeof import("$lib/components/chat/channels/ChatChannelMembersPanel.svelte").default;
  let navigatorOpen = $state(false);
  /** The open picker of people to start a direct message, with the trigger it is anchored to on desktop. */
  let newDirect = $state.raw<{ anchor: HTMLElement | null } | null>(null);
  let membersChannelId = $state<string | null>(null);
  let membersPickerOnOpen = $state(false);
  let MembersPanel = $state<ChatChannelMembersPanelComponent | null>(null);
  let membersPanelLoad: Promise<void> | null = null;
  let membersTrigger = $state<HTMLButtonElement | null>(null);
  type ChatChannelNotesPanelComponent =
    typeof import("$lib/components/chat/channels/ChatChannelNotesPanel.svelte").default;
  let notesChannelId = $state<string | null>(null);
  let NotesPanel = $state<ChatChannelNotesPanelComponent | null>(null);
  let navigatorMode = $state<ChatNavigatorMode>("groups");
  let navigatorAnchorElement = $state<HTMLButtonElement | null>(null);
  let groupTriggerElement = $state<HTMLButtonElement | null>(null);
  let projectTriggerElement = $state<HTMLButtonElement | null>(null);
  let channelTriggerElement = $state<HTMLButtonElement | null>(null);
  let directTriggerElement = $state<HTMLButtonElement | null>(null);
  let identityElement = $state<HTMLDivElement | null>(null);
  let headerElement = $state<HTMLDivElement | null>(null);
  let navigatorPanelElement = $state<HTMLDivElement | null>(null);
  let navigatorPanelStyle = $state("");
  let navigatorPanelMaxHeight = $state(0);
  const navigatorHover = createHoverMenu({
    isOpen: () => navigatorOpen,
    close: () => {
      navigatorOpen = false;
    },
  });
  $effect(() => {
    if (!navigatorOpen) navigatorHover.cancel();
  });
  $effect(() => () => navigatorHover.cancel());
  /** The last failed open folder action and the working folder it was for; shown only while that folder is selected. */
  let actionError = $state.raw<{ folderId: string; message: string } | null>(null);
  const selectedProject = $derived(projects.selectedProject);
  const selectedGroup = $derived(projects.selectedGroup);
  /**
   * The project crumb lists its group's projects; a project outside every group has no group crumb, so its crumb lists
   * the groups, which end with the projects outside every group.
   */
  const projectCrumbMode = $derived<ProjectNavigatorPanelMode>(selectedGroup ? "projects" : "groups");
  const selectedChannel = $derived(chat.selectedChannel);
  /** The direct conversation the timeline shows in place of a channel. */
  const directConversation = $derived(chat.directConversation);
  /**
   * Who reads the open place, named only when it is not the whole project: a private or held channel, or a direct
   * conversation whose messages may not reach the other person yet.
   */
  const audience = $derived.by((): { kind: string; label: string } | null => {
    if (selectedChannel?.audience === "private") return { kind: "private", label: t("collaboration.privateChat.state.active") };
    if (selectedChannel?.audience === "held") return { kind: "held", label: t("collaboration.privateChat.onlyThisDevice") };
    if (selectedChannel || !directConversation) return null;
    const reach = directConversation.standing ? directConversationReach(directConversation.standing) : null;
    switch (reach) {
      case "only_this_device": return { kind: "held", label: t("collaboration.privateChat.onlyThisDevice") };
      case "setting_up": return { kind: "pending", label: t("collaboration.privateChat.state.pending") };
      case "not_added": return { kind: "not_added", label: t("collaboration.privateChat.notAddedYet") };
      case null: return null;
    }
  });
  const selectedProjectChannels = $derived(
    selectedProject ? chatSidebarOrder.sortChannels(selectedProject.id, chat.listedChannelsForProject(selectedProject.id)) : [],
  );
  const selectedFolder = $derived(chat.selectedWorkingFolder);
  const visibleActionError = $derived(
    actionError && actionError.folderId === selectedFolder?.workingFolder.id ? actionError.message : null,
  );
  const memberSummary = $derived(summarizeChannelMembers(selectedChannel?.memberships ?? []));
  const memberStackAgents = $derived(chat.agents
    .filter((agent) => memberSummary.agentIds.has(agent.participant.id))
    .slice(0, MEMBER_STACK_LIMIT - 1));

  function triggerForMode(mode: ChatNavigatorMode): HTMLButtonElement | null {
    if (mode === "groups") return selectedGroup ? groupTriggerElement : projectTriggerElement;
    if (mode === "projects") return projectTriggerElement;
    if (mode === "direct") return directTriggerElement;
    return channelTriggerElement;
  }

  function refreshNavigatorGeometry(): void {
    if (mobilePresentation) {
      navigatorPanelStyle = "";
      navigatorPanelMaxHeight = 0;
      return;
    }
    if (!navigatorOpen || !navigatorAnchorElement) return;
    const anchor = navigatorAnchorElement.getBoundingClientRect();
    const rect = headerElement?.closest(".chat-workspace")?.getBoundingClientRect();
    const geometry = projectNavigatorPanelGeometry({
      anchorLeft: anchor.left,
      anchorBottom: anchor.bottom,
      viewportWidth: viewport.width,
      viewportHeight: viewport.height,
      boundsLeft: rect?.left ?? 0,
      boundsRight: rect?.right ?? viewport.width,
      boundsTop: rect?.top ?? 0,
      boundsBottom: rect?.bottom ?? viewport.height,
    });
    navigatorPanelStyle = `left:${Math.round(geometry.left)}px;top:${Math.round(geometry.top)}px;width:${Math.round(geometry.width)}px`;
    navigatorPanelMaxHeight = geometry.height;
  }

  function openNavigator(mode: ChatNavigatorMode): void {
    if (editingTitle) return;
    navigatorMode = mode;
    navigatorAnchorElement = triggerForMode(mode);
    navigatorOpen = true;
    requestAnimationFrame(refreshNavigatorGeometry);
  }

  function toggleNavigator(mode: ChatNavigatorMode): void {
    const triggerPanelOpen = navigatorOpen && navigatorMode === mode;
    if (navigatorHover.claimClick(triggerPanelOpen)) return;
    if (triggerPanelOpen) navigatorOpen = false;
    else openNavigator(mode);
  }

  function handleWindowPointerDown(event: PointerEvent): void {
    if (mobilePresentation) return;
    const target = event.target;
    if (!(target instanceof Node)) return;
    if (navigatorOpen && !identityElement?.contains(target) && !navigatorPanelElement?.contains(target)) navigatorOpen = false;
  }

  function selectProject(): void {
    navigatorOpen = false;
  }

  async function selectChannel(channelId: string): Promise<void> {
    await chat.selectChannel(channelId);
    navigatorOpen = false;
  }

  function openChannelInNewTab(channel: ChatChannelRead, intent: OpenInNewTabIntent): void {
    openPlaceInTab({
      kind: "chat",
      projectId: channel.projectId,
      item: { type: "chat-channel", id: channel.id },
    }, intent);
    if (!intent.background) navigatorOpen = false;
  }

  function createChannel(): void {
    navigatorOpen = false;
    paneEvents.dispatchEvent(new Event("ganbaru:chat-new-channel"));
  }

  function selectDirect(target: ChatDirectConversationTarget): void {
    chat.openDirectConversation(target);
    navigatorOpen = false;
  }

  /** Whether this device can start a direct message in the selected project. */
  const canStartDirect = $derived.by(() => {
    const view = selectedProject ? privateConversationsView(privateConversations.read(selectedProject.id)) : null;
    return view !== null && canStartPrivateConversation(view);
  });

  /** Opens the picker of people to start a direct message with, anchored to the trigger that asked for it. */
  function createDirect(anchor: HTMLElement | null): void {
    navigatorOpen = false;
    newDirect = { anchor };
  }

  /** Opens the direct conversation a pick reached. */
  function openPickedDirect(target: ChatDirectConversationTarget): void {
    newDirect = null;
    selectDirect(target);
  }

  /** The breadcrumb's add button starts what the open place is: a direct message in one, otherwise a channel. */
  const createsDirect = $derived(!selectedChannel && directConversation !== null);

  const membersOpen = $derived(membersChannelId !== null && membersChannelId === chat.selectedChannelId);

  /** Load the members panel only when the trigger is approached or used. */
  function loadMembersPanel(): Promise<void> {
    if (MembersPanel) return Promise.resolve();
    membersPanelLoad ??= import("$lib/components/chat/channels/ChatChannelMembersPanel.svelte")
      .then((module) => { MembersPanel = module.default; })
      .catch((error: unknown) => {
        console.error("Load Chat members panel failed", error);
        membersChannelId = null;
      })
      .finally(() => { membersPanelLoad = null; });
    return membersPanelLoad;
  }

  function toggleChannelMembers(): void {
    if (!selectedChannel) return;
    membersPickerOnOpen = false;
    membersChannelId = membersOpen ? null : selectedChannel.id;
    if (membersChannelId) void loadMembersPanel();
  }

  function closeChannelMembers(): void {
    membersChannelId = null;
    membersPickerOnOpen = false;
  }

  /** Reopens the panel for a surface that had to close while Settings covered it. */
  $effect(() => {
    const openMembers = (event: Event): void => {
      const detail = readChatOpenMembersDetail(event);
      if (!detail || detail.channelId !== chat.selectedChannelId) return;
      membersPickerOnOpen = detail.addMembers;
      membersChannelId = detail.channelId;
      void loadMembersPanel();
    };
    paneEvents.addEventListener(CHAT_OPEN_MEMBERS_EVENT, openMembers);
    return () => paneEvents.removeEventListener(CHAT_OPEN_MEMBERS_EVENT, openMembers);
  });

  const notesOpen = $derived(notesChannelId !== null && notesChannelId === chat.selectedChannelId);

  /** Opens the notes panel the members panel asked for, loading it on first use. */
  $effect(() => {
    const openNotes = (event: Event): void => {
      const detail = readChatOpenChannelNotesDetail(event);
      if (!detail || detail.channelId !== chat.selectedChannelId) return;
      notesChannelId = detail.channelId;
      if (NotesPanel) return;
      import("$lib/components/chat/channels/ChatChannelNotesPanel.svelte")
        .then((module) => { NotesPanel = module.default; })
        .catch((error: unknown) => {
          console.error("Load Chat channel notes panel failed", error);
          notesChannelId = null;
        });
    };
    paneEvents.addEventListener(CHAT_OPEN_CHANNEL_NOTES_EVENT, openNotes);
    return () => paneEvents.removeEventListener(CHAT_OPEN_CHANNEL_NOTES_EVENT, openNotes);
  });

  async function commitTitle(title: string): Promise<void> {
    if (!selectedChannel || selectedChannel.isDefault || !editingTitle) return;
    await chat.updateChannelDetails(selectedChannel, title, selectedChannel.topic);
    editingTitle = false;
  }

  /**
   * Opens a working folder in the system file manager and records a failure against that folder.
   *
   * @param folderId The working folder to open.
   */
  function openFolder(folderId: string): void {
    actionError = null;
    void chat.openWorkingFolder(folderId).catch((error: unknown) => {
      actionError = { folderId, message: chatErrorMessage(error, t("chatErrors.actions.channelAction")) };
    });
  }

  $effect(() => {
    if (!navigatorOpen) return;
    void viewport.width;
    void viewport.height;
    requestAnimationFrame(refreshNavigatorGeometry);
  });

  const mobileTopBarLeading = getMobileTopBarLeading();
  $effect(() => {
    if (!mobilePresentation) return;
    return mobileTopBarLeading.provide(topBarSwitcher);
  });
</script>

<!-- The phone draws the project switcher at the start of its top bar. -->
{#snippet topBarSwitcher()}
  <MobileContextSwitcher
    title={selectedProject?.name ?? t("chat.title")}
    expanded={navigatorOpen}
    onclick={() => toggleNavigator(selectedProject ? (createsDirect ? "direct" : "channels") : "projects")}
  >
    {#snippet icon()}
      {#if selectedProject}
        <ProjectIcon name={selectedProject.icon} size={identityIconSize} strokeWidth={identityIconStrokeWidth} emojiScale={identityEmojiScale} />
      {:else}
        <MessageSquare size={identityIconSize} strokeWidth={identityIconStrokeWidth} />
      {/if}
    {/snippet}
  </MobileContextSwitcher>
{/snippet}

<svelte:window onpointerdown={handleWindowPointerDown} />

<!-- A private or held channel shows a lock; its label is read aloud always and shown once the header has room. -->
{#snippet audienceBadge()}
  {#if audience}
    <span class="flex shrink-0 items-center gap-1 px-1 text-xs text-muted-foreground" data-chat-channel-audience={audience.kind}>
      <Lock size={12} aria-hidden="true" class="shrink-0" />
      <span class="sr-only @min-[520px]:not-sr-only @min-[520px]:truncate">{audience.label}</span>
    </span>
  {/if}
{/snippet}

<div bind:this={headerElement} class={cn("chat-workspace-header flex min-w-0 items-center", mobilePresentation ? "gap-0 overflow-hidden pl-(--mobile-chrome-inset)" : "gap-1 overflow-x-auto pl-3")} class:mobilePresentation style={`height:var(--toolbar-h);padding-right:${mobilePresentation ? "var(--mobile-chrome-inset)" : `var(--chat-header-action-inset, ${reserveGlobalActions ? "6.5rem" : "0.75rem"})`}`} onscroll={refreshNavigatorGeometry} data-chat-workspace-header>
  {#if showRailButton}<button bind:this={railButtonElement} type="button" class={toolbarIconButtonClass} aria-label={t("chat.openRail")} data-chat-rail-button onclick={onOpenRail}>{#if mobilePresentation}<PanelLeft size={16} strokeWidth={1.75} />{:else}<Menu size={14} />{/if}</button>{/if}
  <div bind:this={identityElement} class={cn("relative", mobilePresentation ? "flex min-w-0 flex-1 items-center gap-1 overflow-hidden" : "min-w-36 shrink-0 min-[760px]:max-w-3xl")}>
    {#if mobilePresentation}
      {#if selectedChannel && editingTitle && !selectedChannel.isDefault}
        <div class="flex h-12 min-w-0 flex-1 items-center px-1 text-identity font-medium"><div class="min-w-0 flex-1"><ChatTitleEditor title={selectedChannel.name} onCommit={commitTitle} onCancel={() => { editingTitle = false; }} /></div></div>
      {:else if projectViewSwitcher || selectedChannel || directConversation}
        <div class="flex h-12 min-w-0 flex-1 items-center">
          {#if projectViewSwitcher}{@render projectViewSwitcher()}{/if}
          <!-- The context switcher names only the project, so the row names the open channel in the view switcher type. -->
          {#if selectedChannel}<span class="min-w-0 flex-1 truncate px-1.5 text-xs font-medium text-foreground" data-mobile-channel-name>#{selectedChannel.name}</span>{@render audienceBadge()}
          {:else if directConversation}<span class="flex min-w-0 flex-1 items-center gap-1 px-1.5 text-xs font-medium text-foreground" data-mobile-direct-name><UserRound size={12} aria-hidden="true" class="shrink-0" /><span class="truncate">{directConversation.title}</span></span>{@render audienceBadge()}{/if}
        </div>
      {/if}
    {:else}
    <div class="flex h-7 min-w-0 max-w-full items-center gap-0.5 overflow-hidden text-identity font-medium">
      {#if selectedProject}
        {#if selectedGroup}
          <button bind:this={groupTriggerElement} type="button" class={cn("chat-context-segment", navigatorOpen && navigatorMode === "groups" && "bg-accent")} aria-label={t("projects.navigator.open")} aria-expanded={navigatorOpen && navigatorMode === "groups"} data-chat-group-trigger onpointerenter={(event) => { navigatorHover.enterTrigger(event, () => openNavigator("groups")); }} onpointerleave={navigatorHover.leave} onclick={() => toggleNavigator("groups")}><ProjectIcon name={selectedGroup.icon} size={identityIconSize} strokeWidth={identityIconStrokeWidth} emojiScale={identityEmojiScale} /><span class="truncate">{selectedGroup.name}</span></button>
          <span class="chat-context-divider">/</span>
        {/if}
        <button bind:this={projectTriggerElement} type="button" class={cn("chat-context-segment", navigatorOpen && navigatorMode === projectCrumbMode && "bg-accent")} aria-label={t("projects.navigator.open")} aria-expanded={navigatorOpen && navigatorMode === projectCrumbMode} data-chat-project-trigger onpointerenter={(event) => { navigatorHover.enterTrigger(event, () => openNavigator(projectCrumbMode)); }} onpointerleave={navigatorHover.leave} onclick={() => toggleNavigator(projectCrumbMode)}><ProjectIcon name={selectedProject.icon} size={identityIconSize} strokeWidth={identityIconStrokeWidth} emojiScale={identityEmojiScale} /><span class="truncate">{selectedProject.name}</span>{#if !selectedChannel && !directConversation}<WorkspaceBreadcrumbTerminalIcon kind="chevron" context="chat" class="shrink-0 text-muted-foreground" />{/if}</button>
        {#if selectedChannel}
          <span class="chat-context-divider">/</span>
          {#if editingTitle && !selectedChannel.isDefault}
            <div class="min-w-36 max-w-64 px-1"><ChatTitleEditor title={selectedChannel.name} onCommit={commitTitle} onCancel={() => { editingTitle = false; }} /></div>
          {:else}
            <button bind:this={channelTriggerElement} type="button" class={cn("chat-context-segment", navigatorOpen && navigatorMode === "channels" && "bg-accent")} aria-label={t("chat.channels.navigatorLabel")} aria-expanded={navigatorOpen && navigatorMode === "channels"} data-chat-channel-trigger onpointerenter={(event) => { navigatorHover.enterTrigger(event, () => openNavigator("channels")); }} onpointerleave={navigatorHover.leave} onclick={() => toggleNavigator("channels")}><Hash size={identityIconSize} strokeWidth={identityIconStrokeWidth} class="shrink-0" /><span class="truncate">{selectedChannel.name}</span><WorkspaceBreadcrumbTerminalIcon kind="chevron" context="chat" class="shrink-0 text-muted-foreground" /></button>
          {/if}
          {@render audienceBadge()}
          {#if selectedChannel.topic && !explorerExpanded}<span class="hidden max-w-80 truncate px-1 text-xs text-muted-foreground @min-[760px]:inline" data-chat-channel-topic>{selectedChannel.topic}</span>{/if}
        {:else if directConversation}
          <span class="chat-context-divider">/</span>
          <button bind:this={directTriggerElement} type="button" class={cn("chat-context-segment", navigatorOpen && navigatorMode === "direct" && "bg-accent")} aria-label={t("collaboration.privateChat.section")} aria-expanded={navigatorOpen && navigatorMode === "direct"} data-chat-direct-trigger onpointerenter={(event) => { navigatorHover.enterTrigger(event, () => openNavigator("direct")); }} onpointerleave={navigatorHover.leave} onclick={() => toggleNavigator("direct")}><UserRound size={identityIconSize} strokeWidth={identityIconStrokeWidth} aria-hidden="true" class="shrink-0" /><span class="truncate" data-chat-direct-title>{directConversation.title}</span><WorkspaceBreadcrumbTerminalIcon kind="chevron" context="chat" class="shrink-0 text-muted-foreground" /></button>
          {@render audienceBadge()}
        {/if}
        <button type="button" class="chat-inline-new-button" aria-label={createsDirect ? t("collaboration.privateChat.openDirect") : t("chat.channels.createTitle")} data-chat-new-channel-button disabled={createsDirect && !canStartDirect} onclick={(event) => { if (createsDirect) createDirect(event.currentTarget); else createChannel(); }}><WorkspaceBreadcrumbTerminalIcon kind="plus" /></button>
      {:else}
        <div class="chat-context-segment"><MessageSquare size={identityIconSize} /><span>{t("chat.title")}</span></div>
      {/if}
    </div>
    {/if}
    {#if navigatorOpen}
      {#if mobilePresentation}
        <ProjectPickerMobileDialog
          label={navigatorMode === "channels" ? t("chat.channels.navigatorLabel") : navigatorMode === "direct" ? t("collaboration.privateChat.section") : t("projects.navigator.pickerLabel")}
          closeLabel={t("common.close")}
          onClose={() => { navigatorOpen = false; }}
        >
          {#if navigatorMode === "channels"}
            <ChatChannelPickerPanel
              channels={selectedProjectChannels}
              orderProjectId={selectedProject?.id ?? null}
              selectedChannelId={selectedChannel?.id ?? null}
              isChannelStarred={(channelId) => chatSidebarOrder.isChannelStarred(channelId)}
              frameStyle="height:100%;max-height:100%"
              iconStrokeWidth={identityIconStrokeWidth}
              onChannelSelected={(channel) => selectChannel(channel.id)}
              onCreateChannel={createChannel}
              mobileLayout={mobilePresentation}
              title={selectedProject?.name}
              onBack={() => { navigatorMode = "projects"; }}
              onClose={() => { navigatorOpen = false; }}
            />
          {:else if navigatorMode === "direct"}{#if selectedProject}
            <ChatDirectMessagePickerPanel
              projectId={selectedProject.id}
              selectedConversationId={directConversation?.conversationId ?? null}
              frameStyle="height:100%;max-height:100%"
              iconStrokeWidth={identityIconStrokeWidth}
              onConversationSelected={selectDirect}
              onCreateDirect={canStartDirect ? () => createDirect(directTriggerElement) : undefined}
              mobileLayout={mobilePresentation}
              title={selectedProject.name}
              onBack={() => { navigatorMode = "projects"; }}
              onClose={() => { navigatorOpen = false; }}
            />{/if}
          {:else}
            <ChatProjectNavigator
              selectedProjectId={projects.selectedProjectId}
              selectedGroupId={selectedGroup?.id ?? null}
              iconStrokeWidth={identityIconStrokeWidth}
              showInactiveProjects={projects.showInactiveProjects}
              panelMode="groups"
              onShowInactiveProjectsChange={(value) => { projects.showInactiveProjects = value; }}
              onProjectSelected={selectProject}
              onChannelSelected={() => { navigatorOpen = false; }}
              onCreateChannel={() => { createChannel(); }}
              mobileLayout={mobilePresentation}
              initialMobileGroupId={navigatorMode === "projects" ? selectedGroup?.id ?? null : null}
              onMobileProjectOpened={() => { navigatorMode = "channels"; }}
              onClose={() => { navigatorOpen = false; }}
            />
          {/if}
        </ProjectPickerMobileDialog>
      {:else}
        <div bind:this={navigatorPanelElement} class="fixed z-80" style={navigatorPanelStyle} role="dialog" tabindex="-1" aria-label={navigatorMode === "channels" ? t("chat.channels.navigatorLabel") : navigatorMode === "direct" ? t("collaboration.privateChat.section") : t("projects.navigator.pickerLabel")} onpointerenter={navigatorHover.enterPanel} onpointerleave={navigatorHover.leave} onpointerdown={navigatorHover.pin} onkeydown={navigatorHover.pin}>
          {#if navigatorMode === "channels"}
            <ChatChannelPickerPanel
              channels={selectedProjectChannels}
              orderProjectId={selectedProject?.id ?? null}
              selectedChannelId={selectedChannel?.id ?? null}
              isChannelStarred={(channelId) => chatSidebarOrder.isChannelStarred(channelId)}
              frameStyle={`width:100%;max-height:${navigatorPanelMaxHeight}px`}
              iconStrokeWidth={identityIconStrokeWidth}
              onChannelSelected={(channel) => selectChannel(channel.id)}
              onChannelOpenInNewTab={tabs.canOpenTabs ? openChannelInNewTab : undefined}
              onCreateChannel={createChannel}
            />
          {:else if navigatorMode === "direct"}{#if selectedProject}
            <ChatDirectMessagePickerPanel
              projectId={selectedProject.id}
              selectedConversationId={directConversation?.conversationId ?? null}
              frameStyle={`width:100%;max-height:${navigatorPanelMaxHeight}px`}
              iconStrokeWidth={identityIconStrokeWidth}
              onConversationSelected={selectDirect}
              onCreateDirect={canStartDirect ? () => createDirect(directTriggerElement) : undefined}
            />{/if}
          {:else}
            <ChatProjectNavigator
              selectedProjectId={projects.selectedProjectId}
              selectedGroupId={selectedGroup?.id ?? null}
              iconStrokeWidth={identityIconStrokeWidth}
              showInactiveProjects={projects.showInactiveProjects}
              panelMode={navigatorMode}
              panelMaxHeight={navigatorPanelMaxHeight}
              onShowInactiveProjectsChange={(value) => { projects.showInactiveProjects = value; }}
              onProjectSelected={selectProject}
              onChannelSelected={() => { navigatorOpen = false; }}
              onCreateChannel={() => { createChannel(); }}
              onClose={() => { navigatorOpen = false; }}
            />
          {/if}
        </div>
      {/if}
    {/if}
    {#if newDirect && selectedProject && canStartDirect}
      <ChatNewDirectPicker projectId={selectedProject.id} anchor={newDirect.anchor} onOpened={openPickedDirect} onClose={() => { newDirect = null; }} />
    {/if}
  </div>
  {#if !mobilePresentation}<div class="flex-1"></div>{/if}
  {#if projectViews && !mobilePresentation}
    {@render projectViews()}
    <div class="mx-1 h-4 w-px shrink-0 bg-border" aria-hidden="true" data-project-view-divider></div>
  {/if}
  {#if visibleActionError}<Notice class="header-action-error max-w-48 text-[0.666667rem]" message={visibleActionError} />{/if}
  <div class={cn("flex shrink-0 items-center", mobilePresentation ? "gap-0" : "gap-1")}>
    {#if selectedFolder?.bindingStatus === "available"}<button type="button" class={toolbarIconButtonClass} title={t("chat.openFolder")} aria-label={t("chat.openFolder")} onclick={() => openFolder(selectedFolder.workingFolder.id)}><FolderOpen size={mobilePresentation ? 16 : 14} strokeWidth={mobilePresentation ? 1.75 : undefined} /></button>{/if}
    {#if selectedChannel}
      <button bind:this={membersTrigger} type="button" class={toolbarMembersTriggerClass} class:open={membersOpen} aria-label={t("chat.organization.membersPanel", memberSummary.count)} data-app-tooltip={t("chat.organization.members")} aria-haspopup="dialog" aria-expanded={membersOpen} data-chat-members-trigger onpointerenter={() => { void loadMembersPanel(); }} onfocus={() => { void loadMembersPanel(); }} onclick={toggleChannelMembers}>
        <span class="chat-members-stack" aria-hidden="true">
          <LocalPersonAvatar size={MEMBER_STACK_AVATAR_SIZE} />
          {#each memberStackAgents as agent (agent.participant.id)}<ChatParticipantAvatar participant={agent.participant} {agent} size={MEMBER_STACK_AVATAR_SIZE} />{/each}
        </span>
        <span class="chat-members-count tabular-nums">{formatNumber(locale, memberSummary.count)}</span>
      </button>
    {/if}
    {#if selectedFolder?.currentBranch}<span class="chat-branch" title={t("chat.header.branch", selectedFolder.currentBranch)}><GitBranch size={13} /><span>{selectedFolder.currentBranch}</span></span>{/if}
    {#if trailingActions}{@render trailingActions()}{/if}
  </div>
</div>

{#if membersOpen && selectedChannel && MembersPanel}
  {@const LoadedMembersPanel = MembersPanel}
  <LoadedMembersPanel anchor={membersTrigger} channel={selectedChannel} mobileLayout={mobilePresentation} initialPickerOpen={membersPickerOnOpen} onClose={closeChannelMembers} />
{/if}

{#if notesOpen && selectedChannel && NotesPanel}
  {@const LoadedNotesPanel = NotesPanel}
  <LoadedNotesPanel anchor={membersTrigger} channel={selectedChannel} mobileLayout={mobilePresentation} onClose={() => { notesChannelId = null; }} />
{/if}

<style>
  .chat-workspace-header :global(.header-action-error .notice-message) { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chat-workspace-header.mobilePresentation { scrollbar-width: none; }
  .chat-workspace-header.mobilePresentation::-webkit-scrollbar { display: none; }
  .chat-context-segment { display:flex;height:1.75rem;min-width:0;align-items:center;gap:0.375rem;border-radius:0.375rem;padding-inline:0.375rem;text-align:left; }
  button.chat-context-segment:hover { background:var(--accent);color:var(--accent-foreground); }
  .chat-context-divider { flex:0 0 auto;padding-inline:0.125rem;font-weight:600;color:var(--muted-foreground); }
  .chat-inline-new-button,.chat-toolbar-icon-button { display:flex;flex:0 0 auto;align-items:center;justify-content:center;color:var(--foreground); }
  .chat-workspace-header:not(.mobilePresentation) :is(.chat-inline-new-button,.chat-toolbar-icon-button) { height:1.75rem;width:1.75rem;border-radius:0.375rem; }
  .chat-members-trigger { display:flex;flex:0 0 auto;align-items:center;gap:0.3rem;padding-inline:0.3rem 0.5rem;color:var(--foreground); }
  .chat-workspace-header:not(.mobilePresentation) .chat-members-trigger { height:1.75rem;border-radius:0.375rem; }
  .chat-members-trigger.open { background-color:var(--accent); }
  @media (hover: hover) {
    .chat-inline-new-button:hover,.chat-toolbar-icon-button:hover,.chat-members-trigger:hover { background-color:var(--accent); }
    .chat-members-trigger:hover .chat-members-stack > :global(span) { box-shadow:0 0 0 1.5px var(--accent); }
  }
  .chat-members-stack { display:flex;align-items:center; }
  .chat-members-stack > :global(span) { flex:0 0 auto;border-radius:22%;box-shadow:0 0 0 1.5px var(--cal-bg); }
  .chat-members-trigger.open .chat-members-stack > :global(span) { box-shadow:0 0 0 1.5px var(--accent); }
  .chat-members-stack > :global(span + span) { margin-inline-start:-0.3rem; }
  .chat-members-count { font-size: calc(0.733333rem * var(--type-scale));font-weight:500; }
  .chat-branch { display:none;min-width:0;max-width:9rem;align-items:center;gap:0.3rem;border-radius:0.375rem;padding:0.25rem 0.4rem;color:var(--muted-foreground);font-size: calc(0.666667rem * var(--type-scale)); }
  .chat-branch span { overflow:hidden;text-overflow:ellipsis;white-space:nowrap; }
  @container chat-shell (min-width:760px) { .chat-branch { display:inline-flex; } }
  /* The phone action row uses the same touch targets and round highlights as the Projects and Notes rows. */
  .mobilePresentation .chat-toolbar-icon-button { width: var(--mobile-chrome-column); }
  .mobilePresentation .chat-members-trigger { padding-inline: 0.125rem 0.25rem; }
</style>
