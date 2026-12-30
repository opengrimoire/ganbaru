import { SvelteSet } from "svelte/reactivity";
import * as chatApi from "$lib/api/chat";
import * as workingFolderApi from "$lib/api/project-working-folders";
import type {
  ChatChangeNotification,
  ChatBehaviorPreferences,
  ChatChannelId,
  ChatConversationId,
  ChatChannelRead,
  ChatChannelPageRead,
  ChatReviewQueueItemRead,
  ChatReviewQueueRead,
  ChatProjectPrimaryWorkingFolderRead,
  ChatReplyThreadId,
  ChatReplyThreadPageRead,
  ChatMessageRead,
  ChatMessageReference,
  ChatMessageSearchResultRead,
  ChatScheduledMessageId,
  ChatScheduledMessageRead,
  ChatAiAgentRead,
  ChatWorkAssignmentId,
  ChatAssignmentReviewRequest,
  ChatAttachmentRead,
  ChatDraftMention,
  ChatInteractionStateRead,
  ChatSettingsRead,
  ChatThreadId,
  ChatThreadShellRead,
  ChatTimelineItemRead,
  ChatTimelinePageRead,
  ProjectWorkingFolderId,
  ProjectWorkingFolderRead,
  CreateProjectWorkingFolderRequest,
  InteractionMode,
  ProviderInstanceConfig,
  ProviderInstanceId,
  ProviderInstanceRead,
  ProviderProbeResult,
  ProviderRefreshResult,
  ProviderSetupTestRead,
  RemoveProviderResult,
  SafetyMode,
  UserInputAnswer,
  UtcTimestamp,
  VersionedJson,
} from "$lib/chat/contracts";
import type { ChatComposerSnapshot } from "$lib/chat/composer/controller";
import type { ChatComposerDocument } from "$lib/chat/composer/rich-text";
import type { ChatOpenReviewDetail } from "$lib/chat/workspace/events";
import { chatErrorCode, chatErrorMessage } from "$lib/chat/error-presentation";
import { translate } from "$lib/i18n/translator.svelte";
import { listenForChatChanges, publishChatChanges, type ChatWindowChanges } from "$lib/chat/window-sync";
import { listenForChatSyncChanges, onChatSyncChanged } from "$lib/chat/sync-events";
import { CHAT_PROVIDER_STATUS_SYNC_TABLE, CHAT_SYNC_TABLES } from "$lib/chat/sync-presentation";
import { listenSyncApplied } from "$lib/api/sync";
import { coalesceRefresh } from "$lib/sync/refresh-coalescer";
import { ChatPaneStores, chatWindowChanges, type ChatChangeIds } from "$lib/stores/chat/pane-stores";
import type { WorkspacePaneScope } from "$lib/workspace-tabs/model";
import { getWorkspacePaneScope } from "$lib/workspace-tabs/pane-scope";
import { registerWindowCloseFlusher } from "$lib/windows/close-flush";
import { AsyncFrameKeyedCoalescer } from "$lib/chat/timeline/frame-coalescer";
import { agentsWithoutModel } from "$lib/chat/agents/agent-model";
import { localChatParticipant } from "$lib/chat/agents/local-participant.svelte";
import { providerBecameReady, readyProviderInstances } from "$lib/chat/agents/agent-setup";
import { getProjectsStore, type ProjectsStore } from "$lib/stores/projects.svelte";
import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
import { preferredProjectWorkingFolder } from "$lib/chat/workspace/working-folder-selection";
import { chatPanelScope, chatPanelVisibility, type ChatPanelScope } from "$lib/chat/workspace/panel-visibility.svelte";
import { readLastChatChannelId, saveLastChatChannelId } from "$lib/chat/channel-sections";
import { listsAmongProjectChannels, type DirectConversationStanding } from "$lib/chat/private-conversations";
import { onCollaborationChanged } from "$lib/api/collaboration-events";
import {
  ChatOrganizationalController,
  type ChatOrganizationalDraft,
  type ChatOrganizationalPostOptions,
} from "$lib/stores/chat/organizational-controller.svelte";
import { ChatCommunicationController } from "$lib/stores/chat/communication-controller.svelte";
import { ChatReviewQueueController } from "$lib/stores/chat/review-queue-controller.svelte";
import { channelNeedsVisit } from "$lib/chat/review-queue/model";
import { ChatTimelineController } from "$lib/stores/chat/timeline-controller.svelte";
import { ExactExecutionReadCache, type ExactExecutionRead } from "$lib/chat/timeline/reply-thread-model";
import {
  fullNativeChange,
  mergeNativeChanges,
  nativeChangeFromNotification,
  planNativeRefresh,
  type ChatNativeChange,
} from "$lib/stores/chat/native-change-routing";
import {
  chatChangeKey,
  chatReadClaim,
  type ChatChangeKey,
  type ChatReadClaim,
} from "$lib/chat/notifications/background-reads";
import { ChatConfigurationController } from "$lib/stores/chat/configuration-controller.svelte";
import { ChatChannelNavigationController } from "$lib/stores/chat/channel-navigation-controller.svelte";
import { ChatThreadCollectionController } from "$lib/stores/chat/thread-collection-controller.svelte";
import { ChatComposerDefaultsCoordinator } from "$lib/stores/chat/composer-defaults-coordinator";
import {
  ChatComposerRuntimeController,
  composerSeedForThread,
  type ChatComposerSendOptions,
  type ChatThreadTurnRef,
} from "$lib/stores/chat/composer-runtime-controller.svelte";

export type { ChatOrganizationalDraft, ChatOrganizationalPostOptions } from "$lib/stores/chat/organizational-controller.svelte";

const localExecutionAvailable = platformHasCapability(
  BUILD_PLATFORM_PROFILE,
  "chat.local-execution",
);
export type { ChatComposerSendOptions, ChatThreadTurnRef } from "$lib/stores/chat/composer-runtime-controller.svelte";

/** A direct conversation a pane shows in place of a channel. */
export interface ChatDirectConversationTarget {
  conversationId: ChatConversationId;
  projectId: string;
  /** The other person's name, which titles the conversation. */
  title: string;
  /** Where its setup stands, once the sidebar has read it, so the pane says when messages reach nobody yet. */
  standing: DirectConversationStanding | null;
}

/** The unsent message of a direct conversation: the composer document, its Markdown, its channel links, and the attachments imported for it. */
export interface ChatDirectDraft {
  document: ChatComposerDocument;
  markdown: string;
  references: readonly ChatMessageReference[];
  attachments: readonly ChatAttachmentRead[];
}

/** What a pane shows: one channel, or one direct conversation in place of a channel. */
type ChatPaneTarget =
  | { kind: "channel"; channelId: ChatChannelId }
  | ({ kind: "direct" } & ChatDirectConversationTarget);

/** Channels whose open reply thread is remembered, matching the bound on per-channel panel state. */
const MAX_REMEMBERED_CHANNEL_REPLY_THREADS = 64;
/** Reply threads whose exact execution reads are kept for an instant return to them. */
const EXACT_EXECUTION_READ_THREADS = 8;
const paneStores = new ChatPaneStores<ChatStore>();

/**
 * Vault-wide Chat state that every pane's store shows, loaded by the primary pane's store. It lives as long as the
 * WebView, as pane stores do, so its configuration controller is never disposed and its listener ends with the
 * WebView.
 */
class ChatSharedState {
  agents = $state<ChatAiAgentRead[]>([]);
  archivedAgents = $state<ChatAiAgentRead[]>([]);
  providerDiscoveryStarted = false;
  /** Bumped by {@link resetAgents} and every agent read, so an earlier read or one for an earlier vault is dropped. */
  private agentReadGeneration = 0;
  readonly configuration = new ChatConfigurationController({
    onSettingsChanged: () => {
      for (const store of paneStores.all()) store.scheduleComposerDefaults();
      this.refreshAgentsForNewProviders();
      this.startWorkForReadyProviders();
    },
  });
  /** The providers ready on this device in the last settings seen, `null` before the first settings of a vault. */
  private readyProviders: Set<ProviderInstanceId> | null = null;

  /**
   * Starts the work an enrolled device sent here that waited for its provider, once a provider turns ready on this
   * device. The first settings of a vault only record the ready providers, since loading Chat already recovers work.
   */
  private startWorkForReadyProviders(): void {
    const settings = this.configuration.settings;
    if (!localExecutionAvailable || !settings) {
      this.readyProviders = null;
      return;
    }
    const ready = readyProviderInstances(settings.providerInstances);
    const previous = this.readyProviders;
    this.readyProviders = ready;
    if (!previous || !providerBecameReady(previous, ready)) return;
    void chatApi.recoverChatAssignmentDispatchJobs().catch((error: unknown) => {
      console.error("Chat work recovery after a provider turned ready failed", error);
    });
  }

  /**
   * Rereads the agents when the settings name a provider family that no agent covers yet. Reading the agents creates
   * the agent of each provider this device has, so a provider found by discovery or set up in Settings becomes
   * mentionable without reopening Chat.
   */
  private refreshAgentsForNewProviders(): void {
    const settings = this.configuration.settings;
    if (!settings) return;
    const covered = new Set([...this.agents, ...this.archivedAgents].map((agent) => agent.providerFamilyId));
    if (settings.providerInstances.every((provider) => covered.has(provider.configuration.familyId))) return;
    const generation = this.agentReadGeneration + 1;
    void this.reloadAgents()
      .catch((error: unknown) => {
        if (generation === this.agentReadGeneration) console.error("Chat agent refresh after a provider change failed", error);
      });
  }

  /** Forgets the agents of the previous vault and any read still in flight for it. */
  resetAgents(): void {
    this.agentReadGeneration += 1;
    this.agents = [];
    this.archivedAgents = [];
  }

  /**
   * Rereads the active and archived agents. The lists apply only when no newer read or vault reset started meanwhile,
   * so a read that finishes late never replaces a newer list or shows another vault's agents.
   *
   * @returns Whether the read applied.
   */
  async reloadAgents(): Promise<boolean> {
    const generation = this.beginAgentRead();
    const [agents, archivedAgents] = await Promise.all([chatApi.listChatAgents(false), chatApi.listChatAgents(true)]);
    return this.applyAgentRead(generation, agents, archivedAgents);
  }

  /** Starts an agent read, superseding every read already in flight, and returns its generation. */
  beginAgentRead(): number {
    return ++this.agentReadGeneration;
  }

  /**
   * Applies the agent lists a read returned, unless a newer read or vault reset started after it.
   *
   * @returns Whether the lists applied.
   */
  applyAgentRead(generation: number, agents: ChatAiAgentRead[], archivedAgents: ChatAiAgentRead[]): boolean {
    if (generation !== this.agentReadGeneration) return false;
    this.agents = agents;
    this.archivedAgents = archivedAgents;
    return true;
  }
  /** The vault-wide queue of work that waits for the person, which the notifications list shows. */
  readonly reviewQueue = new ChatReviewQueueController();
}

const shared = new ChatSharedState();

/**
 * The Chat state of one split pane: its channel, thread, reply thread, composer, timeline, and panels. Settings,
 * working folders, and agents are shared by every pane, and only the primary pane's store loads them and
 * remembers its selection for the next launch.
 */
export class ChatStore {
  private readonly channelNavigationController: ChatChannelNavigationController;
  private readonly configurationController: ChatConfigurationController;
  private readonly communicationController: ChatCommunicationController;
  private readonly composerDefaultsCoordinator: ChatComposerDefaultsCoordinator;
  private readonly composerRuntimeController: ChatComposerRuntimeController;
  private readonly organizationalController: ChatOrganizationalController;
  private readonly threadCollectionController: ChatThreadCollectionController;
  private readonly timelineController: ChatTimelineController;
  /** Exact execution reads of recently shown reply threads, kept across remounts of the reply thread view. */
  readonly exactExecutionReads = new ExactExecutionReadCache<ExactExecutionRead>(EXACT_EXECUTION_READ_THREADS);
  /** The channel or direct conversation this pane shows, the one owner of which of them is shown. */
  private selectedTarget = $state.raw<ChatPaneTarget | null>(null);
  agentIdentities = $derived([...this.agents, ...this.archivedAgents]);
  /** The agents whose provider stopped offering their model, whose names say so where they are listed or picked. */
  agentsWithoutModel = $derived(agentsWithoutModel(this.agentIdentities, this.settings));
  openReplyThreadId = $state<ChatReplyThreadId | null>(null);
  /**
   * The reply thread this pane shows on its own, as a workspace tab of its own, or null while it shows a channel.
   * The thread keeps its channel selected for folders and authority, but has panels of its own.
   */
  replyThreadTabId = $state<ChatReplyThreadId | null>(null);
  selectedExecutionRunId = $state<string | null>(null);
  messageAnchorId = $state<string | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  selectedWorkingFolderId = $state<ProjectWorkingFolderId | null>(null);
  /** The primary working folder of the selected channel's project. */
  primaryWorkingFolder = $state<ChatProjectPrimaryWorkingFolderRead | null>(null);
  selectedThreadId = $state<ChatThreadId | null>(null);
  selectedExecutionEnvironmentId = $state<string | null>(null);
  /** Projects whose channel rail is closed; `null` names Chat with no selected project. */
  private readonly closedRailProjects = new SvelteSet<string | null>();

  /** Whether the channel rail is open in the selected project, which each project keeps for the window session. */
  get railOpen(): boolean {
    return !this.closedRailProjects.has(this.projects.selectedProjectId);
  }

  set railOpen(open: boolean) {
    if (open) this.closedRailProjects.delete(this.projects.selectedProjectId);
    else this.closedRailProjects.add(this.projects.selectedProjectId);
  }

  /** The owner of the workspace panels shown now: the selected channel, or the reply thread shown on its own. */
  get panelScope(): ChatPanelScope | null {
    return chatPanelScope(this.selectedChannelId, this.replyThreadTabId);
  }

  /** Whether the panel scope shows its secondary panel; each channel and reply thread tab keeps its own answer. */
  get inspectorOpen(): boolean {
    return chatPanelVisibility.isOpen(this.panelScope, "inspector");
  }

  set inspectorOpen(open: boolean) {
    chatPanelVisibility.setOpen(this.panelScope, "inspector", open);
  }

  /** Whether the panel scope shows its bottom panel; each channel and reply thread tab keeps its own answer. */
  get bottomPanelOpen(): boolean {
    return chatPanelVisibility.isOpen(this.panelScope, "bottom");
  }

  set bottomPanelOpen(open: boolean) {
    chatPanelVisibility.setOpen(this.panelScope, "bottom", open);
  }

  loaded = $state(false);
  private loadRequest = 0;
  private projectSelectionProjectId: string | null = null;
  private projectSelectionPromise: Promise<void> | null = null;
  private channelSelectionRequest = 0;
  /** The latest channel selection that finished or failed; another value means a selection is still loading. */
  private settledChannelSelectionRequest = 0;
  /** Bumped by each search result or review item opened, so only the newest one continues past its reads. */
  private placeNavigationRequest = 0;
  /** The reply thread each channel had open when it was left, in memory for this app session. */
  private readonly openReplyThreadByChannel = new Map<ChatChannelId, ChatReplyThreadId>();
  private channelReadPromise: { channelId: ChatChannelId; promise: Promise<void> } | null = null;
  private loadPromise: Promise<void> | null = null;
  private readonly nativeChanges = new AsyncFrameKeyedCoalescer<string, ChatNativeChange>(
    (threadId, change) => this.refreshNativeChange(threadId, change),
    mergeNativeChanges,
  );
  /** The newest native event sequence handled per thread, so a skipped notification forces a full reread. */
  private readonly lastNativeSequences = new Map<string, number>();
  private vaultGeneration = 0;
  private otherWindowListening = false;
  private syncListening = false;
  /** Unsent direct conversation text per conversation, as Markdown, for this pane's lifetime. */
  private readonly directDrafts = new Map<ChatConversationId, ChatDirectDraft>();
  /** Whether this is the primary pane's store, which loads shared state and persists its selection. */
  private readonly owner: boolean;
  /** The Projects store of this pane's scope, whose selection the pane follows. */
  private readonly projects: ProjectsStore;

  constructor(scope: WorkspacePaneScope) {
    this.owner = scope === "primary";
    this.projects = getProjectsStore(scope);
    this.configurationController = shared.configuration;
    registerWindowCloseFlusher(() => this.flushComposer());
    this.composerDefaultsCoordinator = new ChatComposerDefaultsCoordinator({
      settings: () => this.settings,
      composer: () => this.composer,
      setProvider: (providerInstanceId) => this.setComposerProvider(providerInstanceId),
      setModel: (modelSelection) => this.setComposerModel(modelSelection),
      setModes: (safetyMode, interactionMode) => {
        this.setComposerModes(safetyMode, interactionMode);
      },
      flush: () => this.flushComposer(),
    });
    this.channelNavigationController = new ChatChannelNavigationController({
      currentProjectId: () => this.projects.selectedProjectId,
      selectedChannelId: () => this.selectedChannelId,
      selectChannel: (channelId) => this.selectChannel(channelId),
      clearSelection: () => this.clearSelection(),
      onChanged: (channelId) => this.publishChanges({ channelIds: [channelId] }),
    });
    this.communicationController = new ChatCommunicationController({
      selectedChannelId: () => this.selectedChannelId,
      openReplyThreadId: () => this.openReplyThreadId,
    });
    this.timelineController = new ChatTimelineController({
      selectedThreadId: () => this.selectedThreadId,
    });
    this.threadCollectionController = new ChatThreadCollectionController({
      selectedThreadId: () => this.selectedThreadId,
      selectThread: (threadId) => this.selectThread(threadId),
      onChanged: (threadIds) => this.publishChanges({ threadIds }),
    });
    this.organizationalController = new ChatOrganizationalController({
      selectedChannel: () => this.selectedChannel,
      selectedChannelId: () => this.selectedChannelId,
      openReplyThreadId: () => this.openReplyThreadId,
      upsertChannel: (channel) => {
        this.channelNavigationController.upsert(channel);
        this.publishChanges({ channelIds: [channel.id] });
      },
      loadChannelMessages: (channelId, force) => this.loadChannelMessages(channelId, force),
      applyChannelMessage: (message) => this.communicationController.applyChannelMessage(message),
      loadReplyThread: (replyThreadId, force) => this.loadReplyThread(replyThreadId, force),
      openReplyThread: (replyThreadId) => this.openReplyThread(replyThreadId),
    });
    this.composerRuntimeController = new ChatComposerRuntimeController({
      selectedThread: () => this.selectedThread,
      selectedThreadId: () => this.selectedThreadId,
      selectedWorkingFolderId: () => this.selectedWorkingFolderId,
      selectedExecutionEnvironmentId: () => this.selectedExecutionEnvironmentId,
      setSelectedThreadId: (threadId) => { this.selectedThreadId = threadId; },
      upsertThread: (thread) => this.threadCollectionController.upsert(thread),
      refreshTimeline: (threadId) => this.timelineController.refreshLatest(threadId),
      clearTimeline: () => this.timelineController.clear(),
      setSettings: (settings) => { this.settings = settings; },
      onComposerChanged: () => this.composerDefaultsCoordinator.schedule(),
    });
    paneStores.add(this);
  }

  /** Resumes queued local work and takes over work stranded on a device that can no longer write Chat. */
  private recoverAssignments(): void {
    void chatApi.recoverChatAssignmentDispatchJobs().catch((error: unknown) => {
      console.error("Chat assignment recovery failed", error);
    });
  }

  get selectedWorkingFolder(): ProjectWorkingFolderRead | null {
    return this.workingFolders.find((entry) => entry.workingFolder.id === this.selectedWorkingFolderId) ?? null;
  }

  get settings(): ChatSettingsRead | null {
    return this.configurationController.settings;
  }

  set settings(settings: ChatSettingsRead | null) {
    this.configurationController.setSettings(settings);
  }

  get agents(): ChatAiAgentRead[] { return shared.agents; }
  set agents(agents: ChatAiAgentRead[]) { shared.agents = agents; }
  get archivedAgents(): ChatAiAgentRead[] { return shared.archivedAgents; }
  set archivedAgents(agents: ChatAiAgentRead[]) { shared.archivedAgents = agents; }
  /** The vault-wide queue of work that waits for the person, or `null` before the first read. */
  get reviewQueue(): ChatReviewQueueRead | null { return shared.reviewQueue.queue; }
  set reviewQueue(queue: ChatReviewQueueRead | null) { shared.reviewQueue.queue = queue; }
  /** Why the last review queue refresh failed, while the previous queue stays shown. */
  get reviewQueueError(): string | null { return shared.reviewQueue.error; }

  /** Applies changed shared settings to this pane's composer defaults. */
  scheduleComposerDefaults(): void {
    this.composerDefaultsCoordinator.schedule();
  }

  get workingFolders(): ProjectWorkingFolderRead[] { return this.configurationController.workingFolders; }
  set workingFolders(workingFolders: ProjectWorkingFolderRead[]) { this.configurationController.workingFolders = workingFolders; }
  get providerDiscoveryLoading(): boolean { return this.configurationController.providerDiscoveryLoading; }
  set providerDiscoveryLoading(loading: boolean) { this.configurationController.providerDiscoveryLoading = loading; }
  get activeChannels(): ChatChannelRead[] { return this.channelNavigationController.activeChannels; }
  set activeChannels(channels: ChatChannelRead[]) { this.channelNavigationController.activeChannels = channels; }
  get archivedChannels(): ChatChannelRead[] { return this.channelNavigationController.archivedChannels; }
  set archivedChannels(channels: ChatChannelRead[]) { this.channelNavigationController.archivedChannels = channels; }
  get archivedChannelsLoading(): boolean { return this.channelNavigationController.archivedChannelsLoading; }
  set archivedChannelsLoading(loading: boolean) { this.channelNavigationController.archivedChannelsLoading = loading; }
  get archivedChannelsError(): string | null { return this.channelNavigationController.archivedChannelsError; }
  set archivedChannelsError(error: string | null) { this.channelNavigationController.archivedChannelsError = error; }
  get channelsLoading(): boolean { return this.channelNavigationController.channelsLoading; }
  set channelsLoading(loading: boolean) { this.channelNavigationController.channelsLoading = loading; }
  get channelArchiveOpen(): boolean { return this.channelNavigationController.archiveOpen; }
  set channelArchiveOpen(open: boolean) { this.channelNavigationController.archiveOpen = open; }
  get showArchivedChannelsInPickers(): boolean { return this.channelNavigationController.showArchivedInPickers; }
  set showArchivedChannelsInPickers(show: boolean) { this.channelNavigationController.showArchivedInPickers = show; }
  get activeThreads(): ChatThreadShellRead[] { return this.threadCollectionController.activeThreads; }
  set activeThreads(threads: ChatThreadShellRead[]) { this.threadCollectionController.activeThreads = threads; }
  get archivedThreads(): ChatThreadShellRead[] { return this.threadCollectionController.archivedThreads; }
  set archivedThreads(threads: ChatThreadShellRead[]) { this.threadCollectionController.archivedThreads = threads; }
  get archivedThreadsLoading(): boolean { return this.threadCollectionController.archivedThreadsLoading; }
  set archivedThreadsLoading(loading: boolean) { this.threadCollectionController.archivedThreadsLoading = loading; }

  get composer(): ChatComposerSnapshot { return this.composerRuntimeController.composer; }
  set composer(composer: ChatComposerSnapshot) { this.composerRuntimeController.composer = composer; }
  get composerAttachments(): ChatAttachmentRead[] { return this.composerRuntimeController.attachments; }
  set composerAttachments(attachments: ChatAttachmentRead[]) { this.composerRuntimeController.attachments = attachments; }
  get interaction(): ChatInteractionStateRead | null { return this.composerRuntimeController.interaction; }
  set interaction(interaction: ChatInteractionStateRead | null) { this.composerRuntimeController.interaction = interaction; }
  get interactionLoading(): boolean { return this.composerRuntimeController.interactionLoading; }
  get sendError(): string | null { return this.composerRuntimeController.sendError; }
  set sendError(error: string | null) { this.composerRuntimeController.sendError = error; }
  get draftWorkingFolderId(): ProjectWorkingFolderId | null { return this.composerRuntimeController.draftWorkingFolderId; }
  set draftWorkingFolderId(workingFolderId: ProjectWorkingFolderId | null) { this.composerRuntimeController.draftWorkingFolderId = workingFolderId; }
  get draftThreadId(): ChatThreadId | null { return this.composerRuntimeController.draftThreadId; }
  set draftThreadId(threadId: ChatThreadId | null) { this.composerRuntimeController.draftThreadId = threadId; }
  get pendingUserMessage(): { threadId: ChatThreadId; row: import("$lib/chat/timeline/model").TimelineMessageRow } | null {
    return this.composerRuntimeController.pendingUserMessage;
  }
  set pendingUserMessage(message: { threadId: ChatThreadId; row: import("$lib/chat/timeline/model").TimelineMessageRow } | null) {
    this.composerRuntimeController.pendingUserMessage = message;
  }

  get channelPages(): ChatChannelPageRead[] {
    return this.communicationController.channelPages;
  }

  set channelPages(pages: ChatChannelPageRead[]) {
    this.communicationController.channelPages = pages;
  }

  get channelMessages(): ChatMessageRead[] {
    return this.communicationController.channelMessages;
  }

  set channelMessages(messages: ChatMessageRead[]) {
    this.communicationController.channelMessages = messages;
  }

  /** The channel the loaded channel history belongs to, which trails the selection while a switch loads. */
  get channelMessagesChannelId(): ChatChannelId | null {
    return this.communicationController.channelMessagesChannelId;
  }

  set channelMessagesChannelId(channelId: ChatChannelId | null) {
    this.communicationController.channelMessagesChannelId = channelId;
  }

  get channelMessagesLoading(): boolean {
    return this.communicationController.channelLoading;
  }

  set channelMessagesLoading(loading: boolean) {
    this.communicationController.channelLoading = loading;
  }

  get channelMessagesError(): string | null {
    return this.communicationController.channelError;
  }

  set channelMessagesError(error: string | null) {
    this.communicationController.channelError = error;
  }

  get replyThreadPages(): ChatReplyThreadPageRead[] {
    return this.communicationController.replyThreadPages;
  }

  set replyThreadPages(pages: ChatReplyThreadPageRead[]) {
    this.communicationController.replyThreadPages = pages;
  }

  get replyThread(): ChatReplyThreadPageRead | null {
    return this.communicationController.replyThread;
  }

  set replyThread(replyThread: ChatReplyThreadPageRead | null) {
    this.communicationController.replyThread = replyThread;
  }

  get replyThreadLoading(): boolean {
    return this.communicationController.replyThreadLoading;
  }

  set replyThreadLoading(loading: boolean) {
    this.communicationController.replyThreadLoading = loading;
  }

  get replyThreadError(): string | null {
    return this.communicationController.replyThreadError;
  }

  set replyThreadError(error: string | null) {
    this.communicationController.replyThreadError = error;
  }

  get timelinePages(): ChatTimelinePageRead[] { return this.timelineController.pages; }
  set timelinePages(pages: ChatTimelinePageRead[]) { this.timelineController.pages = pages; }
  get timelineItems(): ChatTimelineItemRead[] { return this.timelineController.items; }
  set timelineItems(items: ChatTimelineItemRead[]) { this.timelineController.items = items; }
  /** Changes with every change to the loaded timeline rows, including a streamed row replaced in place. */
  get timelineRowChanges(): number { return this.timelineController.rowChanges; }
  get timelineLoading(): boolean { return this.timelineController.loading; }
  set timelineLoading(loading: boolean) { this.timelineController.loading = loading; }
  get timelineError(): string | null { return this.timelineController.error; }
  set timelineError(error: string | null) { this.timelineController.error = error; }

  get organizationalDrafts(): Record<string, ChatOrganizationalDraft> {
    return this.organizationalController.drafts;
  }

  get organizationalScrollPositions(): Record<string, number> {
    return this.organizationalController.scrollPositions;
  }

  get scheduledMessagesVersion(): number {
    return this.organizationalController.scheduledMessagesVersion;
  }

  /** Changes when channel notes or note proposal states may have changed in this or another pane. */
  get channelNotesVersion(): number {
    return this.organizationalController.channelNotesVersion;
  }

  /** Changes when channel, project, or app agent settings may have changed in this or another pane or device. */
  get agentSettingsVersion(): number {
    return this.organizationalController.agentSettingsVersion;
  }

  /** Changes when push request states may have changed, including a push that ran after a turn without a person. */
  get pushRequestsVersion(): number {
    return this.organizationalController.pushRequestsVersion;
  }

  /** The channel this pane shows, null while it shows a direct conversation or nothing. */
  get selectedChannelId(): ChatChannelId | null {
    return this.selectedTarget?.kind === "channel" ? this.selectedTarget.channelId : null;
  }

  /** Points the pane at channel `channelId`, or at nothing, without loading it. */
  set selectedChannelId(channelId: ChatChannelId | null) {
    this.selectedTarget = channelId === null ? null : { kind: "channel", channelId };
  }

  /** The direct conversation this pane shows in place of a channel, or null. */
  get directConversation(): ChatDirectConversationTarget | null {
    const target = this.selectedTarget;
    return target?.kind === "direct" ? target : null;
  }

  get selectedChannel(): ChatChannelRead | null {
    return this.selectedChannelId
      ? this.channelNavigationController.find(this.selectedChannelId)
      : null;
  }

  channelsForProject(projectId: string): ChatChannelRead[] {
    return this.channelNavigationController.channelsForProject(projectId);
  }

  /** Reads the channels of any of `projectIds` this pane does not know yet, for views that list several projects. */
  async ensureProjectChannels(projectIds: readonly string[]): Promise<void> {
    if (!this.loaded) return;
    try {
      await this.channelNavigationController.ensureProjects(projectIds);
    } catch (error: unknown) {
      console.error("Chat could not list the channels of new projects", error);
    }
  }

  archivedChannelsForProject(projectId: string): ChatChannelRead[] {
    return this.channelNavigationController.archivedChannelsForProject(projectId);
  }

  /** Active channels a project's channel navigation and pickers list, leaving private and held ones to their section. */
  listedChannelsForProject(projectId: string): ChatChannelRead[] {
    return this.channelsForProject(projectId).filter(listsAmongProjectChannels);
  }

  /** Archived channels the pickers list, leaving private and held ones out like the active listing. */
  listedArchivedChannelsForProject(projectId: string): ChatChannelRead[] {
    return this.archivedChannelsForProject(projectId).filter(listsAmongProjectChannels);
  }

  /** Active channels of the current project that channel cycling steps through, in listing order. */
  get listedActiveChannels(): ChatChannelRead[] {
    return this.activeChannels.filter(listsAmongProjectChannels);
  }

  loadArchivedChannelsForPicker(projectId: string): Promise<void> {
    return this.channelNavigationController.loadArchivedForPicker(projectId);
  }

  get selectedThread(): ChatThreadShellRead | null {
    return this.selectedThreadId
      ? this.threadCollectionController.find(this.selectedThreadId)
      : null;
  }

  /** Opens Chat from cached history and discovers providers without delaying that history. */
  async ensureLoaded(): Promise<void> {
    const vaultGeneration = this.vaultGeneration;
    await this.ensureCachedLoaded();
    if (vaultGeneration === this.vaultGeneration && this.loaded) this.startProviderDiscovery();
  }

  /** Shares workspace hydration, which also starts provider discovery for the vault. */
  private async ensureCachedLoaded(): Promise<void> {
    if (this.loaded) return;
    this.loadPromise ??= this.reload().finally(() => {
      this.loadPromise = null;
    });
    await this.loadPromise;
  }

  /** Starts the bounded Chat working set before the route is opened. */
  async prewarmForProject(projectId: string | null): Promise<void> {
    await this.ensureCachedLoaded();
    if (projectId && this.selectedChannel?.projectId !== projectId) {
      await this.syncProjectSelection(projectId);
    }
  }

  /** Invalidates this pane's vault-scoped Chat state; {@link resetChatForVault} also resets the shared state. */
  resetPaneForVault(): void {
    this.vaultGeneration += 1;
    this.lastNativeSequences.clear();
    this.loadRequest += 1;
    this.channelSelectionRequest += 1;
    this.settledChannelSelectionRequest = this.channelSelectionRequest;
    this.loaded = false;
    this.communicationController.reset();
    this.exactExecutionReads.clear();
    this.channelNavigationController.reset();
    this.organizationalController.reset();
    this.threadCollectionController.reset();
    this.timelineController.reset();
    this.loadPromise = null;
    this.projectSelectionProjectId = null;
    this.projectSelectionPromise = null;
    this.channelReadPromise = null;
    this.selectedTarget = null;
    this.openReplyThreadId = null;
    this.openReplyThreadByChannel.clear();
    this.replyThreadTabId = null;
    this.selectedExecutionRunId = null;
    this.messageAnchorId = null;
    this.selectedWorkingFolderId = null;
    this.primaryWorkingFolder = null;
    this.selectedThreadId = null;
    this.error = null;
    this.loading = false;
    this.composerRuntimeController.reset();
  }

  /** Refreshes local Chat data and starts provider discovery without waiting for it. */
  async reload(): Promise<void> {
    const request = ++this.loadRequest;
    const vaultGeneration = this.vaultGeneration;
    this.loading = true;
    this.error = null;
    try {
      const loaded = this.owner ? await this.loadSharedState() : await this.followSharedState();
      if (!loaded || request !== this.loadRequest || vaultGeneration !== this.vaultGeneration) return;
      const { settings, navigationChannels } = loaded;
      this.channelNavigationController.hydrateNavigation(navigationChannels);
      this.threadCollectionController.resetWindow();
      this.startProviderDiscovery();
      if (this.owner && localExecutionAvailable) this.recoverAssignments();
      await this.projects.ensureLoaded();
      if (request !== this.loadRequest || vaultGeneration !== this.vaultGeneration) return;
      const projectId = this.projects.selectedProjectId;
      if (projectId) {
        await this.loadProjectChannels(projectId);
        const initial = this.initialChannel(projectId);
        if (initial) await this.selectChannel(initial.id);
        else await this.restoreSelection(this.settings ?? settings);
      } else {
        this.channelsLoading = false;
        await this.restoreSelection(this.settings ?? settings);
      }
      const workingFolderId = this.selectedWorkingFolderId;
      if (workingFolderId && !this.selectedChannel) await this.composerRuntimeController.bind(
        workingFolderId,
        this.selectedThreadId,
        composerSeedForThread(this.selectedThread),
      );
      if (request !== this.loadRequest || vaultGeneration !== this.vaultGeneration) return;
      this.loaded = true;
      this.refreshReviewQueue();
      this.listenForOtherWindows();
      this.listenForSync();
      if (!this.owner) return;
      void this.prefetchRememberedProjectChannels(projectId, vaultGeneration);
      void this.configurationController.refreshWorkingFolders().catch((error: unknown) => {
        console.error("Chat working folder reconciliation failed", error);
      });
    } catch (error: unknown) {
      if (request !== this.loadRequest) return;
      this.error = chatErrorMessage(error, translate("chatErrors.actions.loadChat"));
      throw error;
    } finally {
      if (request === this.loadRequest) this.loading = false;
    }
  }

  /** Recovers interrupted turns and loads the settings, working folders, and agents every pane shows. */
  private async loadSharedState(): Promise<{ settings: ChatSettingsRead; navigationChannels: ChatChannelRead[] }> {
    const vaultGeneration = this.vaultGeneration;
    if (localExecutionAvailable) await chatApi.recoverInterruptedChatTurns();
    const agentGeneration = shared.beginAgentRead();
    const [settings, workingFolders, navigationChannels, agents, archivedAgents, localParticipantId] = await Promise.all([
      chatApi.readChatSettings(),
      localExecutionAvailable
        ? workingFolderApi.listCachedProjectWorkingFolders()
        : Promise.resolve([]),
      chatApi.listChatNavigationChannels(),
      chatApi.listChatAgents(false),
      chatApi.listChatAgents(true),
      localChatParticipant.read(),
    ]);
    if (vaultGeneration === this.vaultGeneration) {
      localChatParticipant.apply(localParticipantId);
      shared.applyAgentRead(agentGeneration, agents, archivedAgents);
      this.configurationController.hydrate(settings, workingFolders);
    }
    return { settings, navigationChannels };
  }

  /** Waits for the primary pane's store to load the shared state, then reads this pane's own channel list. */
  private async followSharedState(): Promise<{ settings: ChatSettingsRead; navigationChannels: ChatChannelRead[] } | null> {
    await storeFor("primary").ensureCachedLoaded();
    const navigationChannels = await chatApi.listChatNavigationChannels();
    const settings = this.settings;
    return settings ? { settings, navigationChannels } : null;
  }

  /** Starts at most one automatic discovery per vault, without delaying local history. */
  private startProviderDiscovery(): void {
    if (shared.providerDiscoveryStarted) return;
    shared.providerDiscoveryStarted = true;
    const vaultGeneration = this.vaultGeneration;
    const isCurrentVault = () => vaultGeneration === this.vaultGeneration;
    void this.configurationController.discoverProviders(isCurrentVault).catch(async (error: unknown) => {
      if (!isCurrentVault()) return;
      console.error("Automatic Chat provider discovery failed", error);
      try {
        await this.configurationController.refreshSettings(isCurrentVault);
      } catch (refreshError: unknown) {
        if (isCurrentVault()) console.error("Chat settings refresh after discovery failed", refreshError);
      }
    });
  }

  private async prefetchRememberedProjectChannels(
    selectedProjectId: string | null,
    vaultGeneration: number,
  ): Promise<void> {
    for (const project of this.projects.projects) {
      if (project.id === selectedProjectId || project.status !== "active") continue;
      const rememberedChannelId = readLastChatChannelId(project.id);
      const projectChannels = this.channelNavigationController.channelsForProject(project.id);
      const channel = projectChannels.find((entry) => entry.id === rememberedChannelId)
        ?? projectChannels.find((entry) => entry.isDefault)
        ?? projectChannels[0]
        ?? null;
      if (!channel || this.communicationController.hasCachedChannel(channel.id)) continue;
      try {
        await this.communicationController.prefetchChannel(
          channel.id,
          () => vaultGeneration === this.vaultGeneration,
        );
        if (vaultGeneration !== this.vaultGeneration) return;
      } catch (error: unknown) {
        console.error(`Chat prefetch failed for project ${project.id}`, error);
      }
    }
  }

  async refreshSettings(): Promise<void> {
    return this.configurationController.refreshSettings();
  }

  async ensureArchivedThreads(): Promise<void> {
    return this.threadCollectionController.ensureArchived();
  }

  /**
   * Brings this pane to project `projectId`: reads its channels unless they are the ones listed, and shows its
   * remembered channel unless the pane already shows a channel or a direct conversation of the project.
   */
  syncProjectSelection(projectId: string | null): Promise<void> {
    if (!projectId || !this.loaded) return Promise.resolve();
    if (this.showsChannelOf(projectId) && this.channelNavigationController.hasLoadedProject(projectId)) {
      return Promise.resolve();
    }
    if (this.directConversation?.projectId === projectId) return Promise.resolve();
    if (this.projectSelectionProjectId === projectId && this.projectSelectionPromise) {
      return this.projectSelectionPromise;
    }
    const selection = this.performProjectSelection(projectId);
    const tracked = selection.finally(() => {
      if (this.projectSelectionPromise !== tracked) return;
      this.projectSelectionProjectId = null;
      this.projectSelectionPromise = null;
    });
    this.projectSelectionProjectId = projectId;
    this.projectSelectionPromise = tracked;
    return tracked;
  }

  /** Whether the pane shows a channel of project `projectId`. */
  private showsChannelOf(projectId: string): boolean {
    return this.selectedChannel?.projectId === projectId;
  }

  /**
   * Follows a project selection to that project's remembered channel. A channel of the project the pane already
   * shows stays, such as one a workspace tab or a link opened along with its project, and so does a channel or
   * reply thread shown while the project's channels were read.
   */
  private async performProjectSelection(projectId: string): Promise<void> {
    const channelRequest = this.channelSelectionRequest;
    if (!await this.loadProjectChannels(projectId)) return;
    if (this.projects.selectedProjectId !== projectId || channelRequest !== this.channelSelectionRequest) return;
    if (this.showsChannelOf(projectId)) return;
    const selected = this.initialChannel(projectId);
    if (selected) await this.selectChannel(selected.id);
    else this.clearSelection();
  }

  /** Whether the selected project's active channels were read and every one of them is archived or deleted. */
  get selectedProjectHasNoChannels(): boolean {
    const projectId = this.projects.selectedProjectId;
    return projectId !== null && this.channelNavigationController.hasNoActiveChannels(projectId);
  }

  /** The channel a project opens to: its remembered channel, else its default channel, else its first one. */
  private initialChannel(projectId: string): ChatChannelRead | null {
    const rememberedChannelId = readLastChatChannelId(projectId);
    return this.activeChannels.find((channel) => channel.id === rememberedChannelId)
      ?? this.activeChannels.find((channel) => channel.isDefault)
      ?? this.activeChannels[0]
      ?? null;
  }

  /**
   * Shows a direct conversation in place of a channel. It ends any channel selection still loading, so a late channel
   * read never replaces the conversation, and takes the channel's reply thread and provider thread off screen.
   */
  openDirectConversation(target: ChatDirectConversationTarget): void {
    this.leaveShownChannel();
    this.channelArchiveOpen = false;
    this.selectedTarget = { kind: "direct", ...target };
  }

  /** Shows no conversation, such as in a project whose channels are all archived. */
  private clearSelection(): void {
    this.leaveShownChannel();
    this.selectedTarget = null;
    this.selectedWorkingFolderId = null;
    this.primaryWorkingFolder = null;
    this.composerRuntimeController.discardDraft();
  }

  /** Ends any channel selection still loading and takes the channel's reply thread and provider thread off screen. */
  private leaveShownChannel(): void {
    this.channelSelectionRequest += 1;
    this.settledChannelSelectionRequest = this.channelSelectionRequest;
    this.hideReplyThread();
    this.replyThreadTabId = null;
    this.dropThreadSelection();
  }

  /**
   * Takes the title and setup standing of direct conversation `conversationId` from a newer read of it, when the pane
   * still shows it.
   */
  updateDirectConversation(conversationId: ChatConversationId, title: string, standing: DirectConversationStanding): void {
    const target = this.selectedTarget;
    if (target?.kind !== "direct" || target.conversationId !== conversationId) return;
    const current = target.standing;
    const sameStanding = current !== null
      && current.state === standing.state
      && current.partnerAdmitted === standing.partnerAdmitted
      && current.canFinish === standing.canFinish
      && current.partnerKey === standing.partnerKey;
    if (target.title === title && sameStanding) return;
    this.selectedTarget = { ...target, title, standing };
  }

  /** The unsent message of direct conversation `conversationId`, kept while the pane shows other places. */
  directDraft(conversationId: ChatConversationId): ChatDirectDraft | null {
    return this.directDrafts.get(conversationId) ?? null;
  }

  /** Keeps the unsent message of direct conversation `conversationId`; a draft with no text and no attachment is forgotten. */
  saveDirectDraft(conversationId: ChatConversationId, draft: ChatDirectDraft): void {
    if (draft.markdown.trim().length === 0 && draft.attachments.length === 0) this.directDrafts.delete(conversationId);
    else this.directDrafts.set(conversationId, draft);
  }

  /**
   * Moves the pane off private channel `channelId` once it was discarded, rereading navigation so the next channel
   * is one that still exists.
   */
  async leaveDiscardedChannel(channelId: ChatChannelId): Promise<void> {
    if (this.selectedChannelId !== channelId) return;
    await this.refreshFromSync();
  }

  /**
   * Leaves direct conversation `conversationId` for its project's channel when the pane still shows it, such as after
   * the conversation was discarded or can no longer be read.
   */
  async leaveDirectConversation(conversationId: ChatConversationId): Promise<void> {
    const direct = this.directConversation;
    if (direct?.conversationId !== conversationId) return;
    const channel = this.initialChannel(direct.projectId);
    if (channel) await this.selectChannel(channel.id);
    else this.clearSelection();
  }

  async loadProjectChannels(projectId: string): Promise<boolean> {
    return this.channelNavigationController.loadProject(projectId);
  }

  /**
   * Shows a channel with its conversation, leaving any reply thread this pane showed on its own.
   *
   * @param channelId - The channel to show.
   * @param onSelected - Runs in the step that selects the channel, so a caller can change what surrounds the channel
   * along with it. It never runs when a newer selection supersedes this one or the channel cannot be read.
   */
  async selectChannel(channelId: ChatChannelId, onSelected?: () => void): Promise<void> {
    return this.showChannel(channelId, null, onSelected);
  }

  /**
   * Shows one reply thread of a channel on its own, as a workspace tab does. The channel stays selected for its
   * folders and authority, but the thread keeps panels of its own and never becomes the channel's open reply thread.
   *
   * @param channelId - The channel of the reply thread.
   * @param replyThreadId - The reply thread to show.
   * @param onSelected - Runs in the step that selects the channel, as for {@link selectChannel}.
   */
  async showReplyThreadTab(
    channelId: ChatChannelId,
    replyThreadId: ChatReplyThreadId,
    onSelected?: () => void,
  ): Promise<void> {
    return this.showChannel(channelId, replyThreadId, onSelected);
  }

  private async showChannel(
    channelId: ChatChannelId,
    replyThreadTabId: ChatReplyThreadId | null,
    onSelected?: () => void,
  ): Promise<void> {
    const settled = this.settledChannelSelectionRequest === this.channelSelectionRequest;
    const request = ++this.channelSelectionRequest;
    if (settled && this.switchChannelMode(channelId, replyThreadTabId)) {
      this.settledChannelSelectionRequest = request;
      onSelected?.();
      return;
    }
    try {
      await this.loadShownChannel(request, channelId, replyThreadTabId, onSelected);
    } finally {
      if (request === this.channelSelectionRequest) this.settledChannelSelectionRequest = request;
    }
  }

  /**
   * Switches a settled channel between its feed and one of its reply thread tabs without reading the channel again.
   *
   * @param channelId - Channel that must already be shown.
   * @param replyThreadTabId - Reply thread of the thread tab, or null for the channel feed.
   * @returns Whether the switch happened; false when a full channel load is needed.
   */
  private switchChannelMode(channelId: ChatChannelId, replyThreadTabId: ChatReplyThreadId | null): boolean {
    const channel = this.selectedChannel;
    if (!channel || channel.id !== channelId || this.replyThreadTabId === replyThreadTabId) return false;
    if (this.projects.selectedProjectId !== channel.projectId) return false;
    this.replyThreadTabId = replyThreadTabId;
    this.channelArchiveOpen = false;
    if (replyThreadTabId) this.showReplyThreadOfTab(channelId, replyThreadTabId);
    else this.restoreChannelReplyThread(channelId);
    this.selectedThreadId = null;
    this.selectedExecutionRunId = null;
    this.selectedExecutionEnvironmentId = null;
    if (this.selectedWorkingFolderId) {
      this.composerRuntimeController.ensureDraftThread(this.selectedWorkingFolderId);
    } else {
      this.composerRuntimeController.discardDraft();
    }
    this.interaction = null;
    if (!replyThreadTabId && channelNeedsVisit(channel)) void this.markSelectedChannelRead();
    return true;
  }

  /** Clears the selected provider thread, its run and environment, and its interaction state. */
  private dropThreadSelection(): void {
    this.selectedThreadId = null;
    this.selectedExecutionRunId = null;
    this.selectedExecutionEnvironmentId = null;
    this.interaction = null;
  }

  /** Reads and shows a channel for one selection request, stopping when a newer request starts. */
  private async loadShownChannel(
    request: number,
    channelId: ChatChannelId,
    replyThreadTabId: ChatReplyThreadId | null,
    onSelected?: () => void,
  ): Promise<void> {
    const channel = this.channelNavigationController.find(channelId)
      ?? await chatApi.readChatChannel(channelId);
    if (request !== this.channelSelectionRequest) return;
    this.channelNavigationController.upsert(channel);
    const changedChannel = this.selectedChannelId !== channelId;
    const changedProject = this.selectedChannel?.projectId !== channel.projectId;
    const changedMode = this.replyThreadTabId !== replyThreadTabId;
    this.selectedTarget = { kind: "channel", channelId };
    this.replyThreadTabId = replyThreadTabId;
    // Nothing chosen for the previous channel may stay a target while this channel's folder is read below.
    if (changedChannel) this.dropThreadSelection();
    if (changedProject) {
      this.selectedWorkingFolderId = null;
      this.primaryWorkingFolder = null;
      this.composerRuntimeController.discardDraft();
    }
    // A cached history and the open reply thread appear with the channel instead of after the reads below.
    if (changedChannel) this.communicationController.showCachedChannel(channelId);
    if (replyThreadTabId) this.showReplyThreadOfTab(channelId, replyThreadTabId);
    else if (changedChannel || changedMode) this.restoreChannelReplyThread(channelId);
    if (this.owner) saveLastChatChannelId(channel.projectId, channelId);
    this.channelArchiveOpen = false;
    onSelected?.();
    await this.projects.selectProject(channel.projectId);
    if (request !== this.channelSelectionRequest) return;
    try {
      this.primaryWorkingFolder = await this.configurationController.readPrimaryWorkingFolder(channel.projectId);
    } catch {
      this.primaryWorkingFolder = null;
    }
    const rememberedFolderId = localExecutionAvailable
      ? await workingFolderApi.lastProjectWorkingFolder(channel.projectId)
      : null;
    const fallbackFolder = preferredProjectWorkingFolder(this.workingFolders, channel.projectId, rememberedFolderId);
    this.selectedWorkingFolderId = this.primaryWorkingFolder?.workingFolderId
      ?? fallbackFolder?.workingFolder.id
      ?? null;
    this.selectedThreadId = null;
    this.selectedExecutionRunId = null;
    this.selectedExecutionEnvironmentId = null;
    // The composer and the preview browser address the next session by a draft thread ID until a message starts it.
    if (this.selectedWorkingFolderId) {
      this.composerRuntimeController.ensureDraftThread(this.selectedWorkingFolderId);
    } else {
      this.composerRuntimeController.discardDraft();
    }
    await this.loadChannelMessages(channel.id);
    if (request !== this.channelSelectionRequest) return;
    this.interaction = null;
    if (!replyThreadTabId && channelNeedsVisit(channel)) void this.markSelectedChannelRead();
  }

  /** Shows the reply thread of a thread tab, leaving the channel's remembered reply thread as it was. */
  private showReplyThreadOfTab(channelId: ChatChannelId, replyThreadId: ChatReplyThreadId): void {
    if (this.openReplyThreadId === replyThreadId) return;
    this.hideReplyThread();
    this.openReplyThreadId = replyThreadId;
    void this.loadReplyThread(replyThreadId).catch((error: unknown) => {
      if (this.selectedChannelId !== channelId || this.replyThreadTabId !== replyThreadId) return;
      console.error("Could not open the reply thread of this tab", error);
    });
  }

  async markSelectedChannelRead(): Promise<void> {
    const channel = this.selectedChannel;
    if (!channel || !channelNeedsVisit(channel)) return;
    if (this.channelReadPromise?.channelId === channel.id) return this.channelReadPromise.promise;
    const vaultGeneration = this.vaultGeneration;
    const promise = chatApi.setChatChannelRead(channel.id, true)
      .then((updated) => {
        if (this.vaultGeneration !== vaultGeneration) return;
        this.channelNavigationController.upsert(updated);
        this.publishChanges({ channelIds: [updated.id] });
      })
      .catch((error: unknown) => {
        console.error(`Could not mark #${channel.name} as read`, error);
      })
      .finally(() => {
        if (this.channelReadPromise?.promise === promise) this.channelReadPromise = null;
      });
    this.channelReadPromise = { channelId: channel.id, promise };
    return promise;
  }

  /** Lists and selects a channel a collaboration command created, such as a private channel. */
  async adoptCreatedChannel(channel: ChatChannelRead): Promise<void> {
    await this.channelNavigationController.adopt(channel);
  }

  async createChannel(request: import("$lib/chat/contracts").CreateChatChannelRequest): Promise<ChatChannelRead> {
    return this.channelNavigationController.create(request);
  }

  async updateChannelDetails(channel: ChatChannelRead, name: string, topic: string): Promise<ChatChannelRead> {
    return this.channelNavigationController.updateDetails(channel, name, topic);
  }

  /** Rereads the agents and the selected channel, dropping results that land after a vault switch. */
  async refreshAgents(): Promise<void> {
    const vaultGeneration = this.vaultGeneration;
    await shared.reloadAgents();
    const channelId = this.selectedChannelId;
    if (!channelId || vaultGeneration !== this.vaultGeneration) return;
    const channel = await chatApi.readChatChannel(channelId);
    if (vaultGeneration === this.vaultGeneration) this.channelNavigationController.upsert(channel);
  }

  organizationalDraft(destination: string): ChatOrganizationalDraft {
    return this.organizationalController.draft(destination);
  }

  setOrganizationalDraft(destination: string, draft: ChatOrganizationalDraft): void {
    this.organizationalController.setDraft(destination, draft);
  }

  setOrganizationalScrollPosition(destination: string, scrollTop: number): void {
    this.organizationalController.setScrollPosition(destination, scrollTop);
  }

  async postOrganizationalMessage(
    destination: string,
    options: ChatOrganizationalPostOptions = {},
  ): Promise<import("$lib/chat/contracts").PostChatMessageResult> {
    const result = await this.organizationalController.post(destination, options);
    await this.markSelectedChannelRead();
    return result;
  }

  /** The posted message waiting to load into a composer for editing, or `null`. */
  get postedMessageEditRequest(): import("./chat/organizational-controller.svelte").ChatPostedEditRequest | null {
    return this.organizationalController.postedEditRequest;
  }

  /** Asks the composer of `destination` to load a posted message for editing. */
  requestPostedMessageEdit(destination: string, message: import("$lib/chat/contracts").ChatMessageRead): void {
    this.organizationalController.requestPostedEdit(destination, message);
  }

  /** Clears a handled edit request, leaving a newer one in place. */
  settlePostedMessageEdit(token: number): void {
    this.organizationalController.settlePostedEdit(token);
  }

  /** Saves new content for a posted message in the selected channel and rereads what shows it. */
  async editOrganizationalMessage(
    request: import("$lib/chat/contracts").EditChatMessageRequest,
  ): Promise<import("$lib/chat/contracts").ChatMessageRead> {
    const channelId = this.selectedChannelId;
    const message = await this.organizationalController.editPosted(request);
    this.publishChannelChange(channelId);
    return message;
  }

  /** Deletes a posted message in the selected channel and rereads what shows it. */
  async deleteOrganizationalMessage(
    itemId: import("$lib/chat/contracts").ChatConversationItemId,
  ): Promise<import("$lib/chat/contracts").ChatMessageRead> {
    const channelId = this.selectedChannelId;
    const message = await this.organizationalController.deletePosted(itemId);
    this.publishChannelChange(channelId);
    return message;
  }

  /** Adds or removes the local person's reaction on a posted message and rereads what shows it. */
  async toggleOrganizationalMessageReaction(
    itemId: import("$lib/chat/contracts").ChatConversationItemId,
    reaction: string,
  ): Promise<import("$lib/chat/contracts").ChatMessageRead> {
    const channelId = this.selectedChannelId;
    const message = await this.organizationalController.togglePostedReaction(itemId, reaction);
    this.publishChannelChange(channelId);
    return message;
  }

  async scheduleOrganizationalMessage(
    destination: string,
    scheduledFor: UtcTimestamp,
    options: { alsoSendToChannel?: boolean } = {},
  ): Promise<ChatScheduledMessageRead> {
    const channelId = this.selectedChannelId;
    const scheduled = await this.organizationalController.schedule(destination, scheduledFor, options);
    this.publishChannelChange(channelId);
    return scheduled;
  }

  async listScheduledOrganizationalMessages(destination: string): Promise<ChatScheduledMessageRead[]> {
    return this.organizationalController.listScheduled(destination);
  }

  /** The last scheduled messages read for a destination, or `null` before the first read settles. */
  knownScheduledMessages(destination: string): ChatScheduledMessageRead[] | null {
    return this.organizationalController.scheduledMessagesByDestination[destination] ?? null;
  }

  /** Records the scheduled messages a composer changed, so its summary reopens as it was left. */
  rememberScheduledMessages(destination: string, messages: ChatScheduledMessageRead[]): void {
    this.organizationalController.rememberScheduled(destination, messages);
  }

  async cancelScheduledOrganizationalMessage(id: ChatScheduledMessageId): Promise<void> {
    const channelId = this.selectedChannelId;
    await this.organizationalController.cancelScheduled(id);
    this.publishChannelChange(channelId);
  }

  /** Replaces the content, time, and repeat rule of a scheduled message in the selected channel. */
  async updateScheduledOrganizationalMessage(
    request: import("$lib/chat/contracts").UpdateScheduledChatMessageRequest,
  ): Promise<ChatScheduledMessageRead> {
    const channelId = this.selectedChannelId;
    const scheduled = await this.organizationalController.updateScheduled(request);
    this.publishChannelChange(channelId);
    return scheduled;
  }

  async retryScheduledOrganizationalMessage(id: ChatScheduledMessageId): Promise<ChatScheduledMessageRead> {
    const channelId = this.selectedChannelId;
    const scheduled = await this.organizationalController.retryScheduled(id);
    this.publishChannelChange(channelId);
    return scheduled;
  }

  /**
   * Records that this pane changed agent settings, so open settings views here reread; a channel id also tells other
   * panes and windows to reread that channel.
   */
  agentSettingsChanged(channelId: ChatChannelId | null): void {
    this.organizationalController.agentSettingsVersion += 1;
    if (channelId) this.publishChannelChange(channelId);
  }

  /** Rereads a channel's members and the agents after this pane added or removed agents there. */
  async channelAgentsChanged(channelId: ChatChannelId): Promise<void> {
    this.channelNavigationController.upsert(await chatApi.readChatChannel(channelId));
    await this.refreshAgents();
    this.agentSettingsChanged(channelId);
  }

  /** Records that this pane changed the notes of `channelId`, so open note views here and in other panes and windows reread. */
  channelNotesChanged(channelId: ChatChannelId): void {
    this.organizationalController.channelNotesVersion += 1;
    this.publishChannelChange(channelId);
  }

  /** Schedules the message a person confirmed from an agent's schedule proposal in the selected channel. */
  async confirmScheduleProposal(
    request: import("$lib/chat/contracts").ConfirmScheduleProposalRequest,
  ): Promise<ChatScheduledMessageRead> {
    const channelId = this.selectedChannelId;
    const scheduled = await this.organizationalController.confirmScheduleProposal(request);
    this.publishChannelChange(channelId);
    return scheduled;
  }

  /** Pushes the commit of an agent's push request in `workingFolderId` and posts the confirming reply. */
  async confirmPushRequest(
    request: import("$lib/chat/contracts").ConfirmPushRequestRequest,
    workingFolderId: string,
  ): Promise<import("$lib/chat/contracts").PostChatMessageResult> {
    const channelId = this.selectedChannelId;
    const result = await this.organizationalController.confirmPushRequest(request, workingFolderId);
    this.publishChannelChange(channelId);
    return result;
  }

  async sendScheduledOrganizationalMessageNow(
    id: ChatScheduledMessageId,
  ): Promise<import("$lib/chat/contracts").PostChatMessageResult> {
    return this.organizationalController.sendScheduledNow(id);
  }

  /** Opens a reply thread beside its channel, or in place of the thread a reply thread tab shows. */
  async openReplyThread(replyThreadId: ChatReplyThreadId): Promise<void> {
    this.openReplyThreadId = replyThreadId;
    if (this.replyThreadTabId !== null) this.replyThreadTabId = replyThreadId;
    this.rememberChannelReplyThread(replyThreadId);
    this.selectedExecutionRunId = null;
    await this.loadReplyThread(replyThreadId, true);
  }

  async searchOrganizationalMessages(query: string): Promise<ChatMessageSearchResultRead[]> {
    const normalized = query.trim();
    if (normalized.length < 2) return [];
    return chatApi.searchChatMessages(normalized);
  }

  async openMessageSearchResult(result: ChatMessageSearchResultRead): Promise<void> {
    const isCurrent = await this.openPlaceChannel(result);
    if (!isCurrent()) return;
    if (result.replyThreadId) {
      this.openReplyThreadId = result.replyThreadId;
      this.rememberChannelReplyThread(result.replyThreadId);
      this.selectedExecutionRunId = null;
      await this.communicationController.loadReplyThreadAtCursor(result.replyThreadId, result.anchorCursor);
    } else {
      await this.communicationController.loadChannelAtCursor(result.channelId, result.anchorCursor);
    }
    if (isCurrent()) this.messageAnchorId = result.messageItemId;
  }

  clearMessageAnchor(messageItemId: string): void {
    if (this.messageAnchorId === messageItemId) this.messageAnchorId = null;
  }

  /** Closes the reply thread a person dismissed, so its channel opens without it next time. */
  closeReplyThread(): void {
    this.rememberChannelReplyThread(null);
    this.hideReplyThread();
  }

  /** Takes the open reply thread off screen while its channel keeps it for the next visit. */
  private hideReplyThread(): void {
    this.openReplyThreadId = null;
    this.communicationController.clearReplyThread();
    this.selectedExecutionRunId = null;
  }

  /** Records the reply thread the selected channel shows, or that it shows none. */
  private rememberChannelReplyThread(replyThreadId: ChatReplyThreadId | null): void {
    const channelId = this.selectedChannelId;
    // A reply thread tab never changes which reply thread its channel shows.
    if (!channelId || this.replyThreadTabId !== null) return;
    this.openReplyThreadByChannel.delete(channelId);
    if (!replyThreadId) return;
    this.openReplyThreadByChannel.set(channelId, replyThreadId);
    while (this.openReplyThreadByChannel.size > MAX_REMEMBERED_CHANNEL_REPLY_THREADS) {
      const oldest = this.openReplyThreadByChannel.keys().next().value;
      if (oldest === undefined) break;
      this.openReplyThreadByChannel.delete(oldest);
    }
  }

  /**
   * Shows the reply thread a channel had open when it was left, or none. A thread that can no longer be read is
   * forgotten and stays closed.
   */
  private restoreChannelReplyThread(channelId: ChatChannelId): void {
    const replyThreadId = this.openReplyThreadByChannel.get(channelId) ?? null;
    if (replyThreadId === this.openReplyThreadId) return;
    this.hideReplyThread();
    if (!replyThreadId) return;
    this.openReplyThreadId = replyThreadId;
    void this.loadReplyThread(replyThreadId).catch((error: unknown) => {
      if (this.selectedChannelId !== channelId || this.openReplyThreadId !== replyThreadId) return;
      console.error("Could not reopen the channel's reply thread", error);
      this.closeReplyThread();
    });
  }

  async selectAssignmentExecution(runId: string): Promise<void> {
    const replyThreadId = this.openReplyThreadId;
    const run = this.replyThread?.agentRuns.find((entry) => entry.id === runId) ?? null;
    if (!run?.providerExecutionThreadId) throw new Error("This execution has not started yet");
    let thread = [...this.activeThreads, ...this.archivedThreads]
      .find((entry) => entry.id === run.providerExecutionThreadId) ?? null;
    thread ??= await chatApi.readChatThreadShell(run.providerExecutionThreadId);
    if (this.openReplyThreadId !== replyThreadId
      || !this.replyThread?.agentRuns.some((entry) => entry.id === runId)) return;
    if (thread.scratchGenerationId !== null) {
      this.selectedExecutionRunId = run.id;
      return;
    }
    if (thread.workingFolderId === null) {
      throw new Error("This execution does not have a valid direct working folder");
    }
    this.threadCollectionController.upsert(thread);
    this.selectedExecutionRunId = run.id;
    this.selectThread(thread.id);
  }

  async cancelAssignment(assignmentId: ChatWorkAssignmentId): Promise<void> {
    const expectedRevision = this.replyThread?.assignment?.id === assignmentId
      ? this.replyThread.assignment.revision
      : null;
    if (expectedRevision === null) throw new Error("Work assignment was not loaded");
    const channelId = this.selectedChannelId;
    await chatApi.cancelChatAssignment(assignmentId, expectedRevision);
    this.publishChannelChange(channelId);
    this.refreshReviewQueue();
    if (this.openReplyThreadId) await this.loadReplyThread(this.openReplyThreadId, true);
    if (this.selectedChannelId) await this.loadChannelMessages(this.selectedChannelId, true);
  }

  /**
   * Accepts reviewed work or requests changes with a note, then rereads the thread. Resolves false when the work
   * changed since it was loaded, which records nothing and refreshes the thread instead.
   */
  async reviewAssignment(assignmentId: ChatWorkAssignmentId, review: ChatAssignmentReviewRequest): Promise<boolean> {
    const expectedRevision = this.replyThread?.assignment?.id === assignmentId
      ? this.replyThread.assignment.revision
      : null;
    if (expectedRevision === null) throw new Error("Work assignment was not loaded");
    const channelId = this.selectedChannelId;
    let reviewed = true;
    try {
      await chatApi.reviewChatAssignment(assignmentId, expectedRevision, review);
    } catch (error: unknown) {
      if (chatErrorCode(error) !== "stale_revision") throw error;
      reviewed = false;
    }
    this.publishChannelChange(channelId);
    this.refreshReviewQueue();
    if (this.openReplyThreadId) await this.loadReplyThread(this.openReplyThreadId, true);
    if (this.selectedChannelId) await this.loadChannelMessages(this.selectedChannelId, true);
    return reviewed;
  }

  async retryAssignment(assignmentId: ChatWorkAssignmentId): Promise<void> {
    const expectedRevision = this.replyThread?.assignment?.id === assignmentId
      ? this.replyThread.assignment.revision
      : null;
    if (expectedRevision === null) throw new Error("Work assignment was not loaded");
    const channelId = this.selectedChannelId;
    await chatApi.retryChatAssignment(assignmentId, expectedRevision);
    this.publishChannelChange(channelId);
    this.refreshReviewQueue();
    if (this.openReplyThreadId) await this.loadReplyThread(this.openReplyThreadId, true);
  }

  /** Opens the reply thread of a review queue item, where its question, approval, review, or failure lives. */
  async openReviewItem(
    item: Pick<ChatReviewQueueItemRead, "projectId" | "channelId" | "replyThreadId">,
  ): Promise<void> {
    await this.openAssignmentReplyThread(item);
  }

  /**
   * Builds the request that opens the whole change set of an assignment in the review panel. When the open reply
   * thread ran that assignment here, the review reads the working folder its execution thread used.
   *
   * @param assignmentId Assignment whose authored changes the review shows.
   */
  async assignmentReviewDetail(assignmentId: ChatWorkAssignmentId): Promise<ChatOpenReviewDetail> {
    const detail: ChatOpenReviewDetail = { source: { kind: "assignment", assignmentId }, relativePath: null };
    const assignment = this.replyThread?.assignment;
    const executionThreadId = assignment?.id === assignmentId ? assignment.latestRunProviderThreadId : null;
    if (!executionThreadId) return detail;
    const thread = [...this.activeThreads, ...this.archivedThreads].find((entry) => entry.id === executionThreadId)
      ?? await chatApi.readChatThreadShell(executionThreadId);
    if (thread.workingFolderId === null) return detail;
    return { ...detail, sourceThreadId: thread.id, sourceWorkingFolderId: thread.workingFolderId };
  }

  /**
   * Opens the place of a message that mentions or writes to the person: its channel and reply thread, or its direct
   * conversation in its project, titled by `title` until the pane reads it.
   */
  async openMessagePlace(target: {
    projectId: string;
    conversationId: ChatConversationId;
    channelId: ChatChannelId | null;
    replyThreadId: ChatReplyThreadId | null;
    title: string | null;
  }): Promise<void> {
    if (target.channelId !== null) {
      const isCurrent = await this.openPlaceChannel({ projectId: target.projectId, channelId: target.channelId });
      if (isCurrent() && target.replyThreadId) await this.openReplyThread(target.replyThreadId);
      return;
    }
    const navigation = ++this.placeNavigationRequest;
    this.messageAnchorId = null;
    await this.projects.selectProject(target.projectId);
    if (navigation !== this.placeNavigationRequest) return;
    await this.loadProjectChannels(target.projectId);
    if (navigation !== this.placeNavigationRequest) return;
    this.openDirectConversation({
      conversationId: target.conversationId,
      projectId: target.projectId,
      title: target.title ?? "",
      standing: null,
    });
  }

  /** Selects the project and channel of an assignment and opens its reply thread. */
  private async openAssignmentReplyThread(
    target: Pick<ChatReviewQueueItemRead, "projectId" | "channelId" | "replyThreadId">,
  ): Promise<void> {
    const isCurrent = await this.openPlaceChannel(target);
    if (isCurrent()) await this.openReplyThread(target.replyThreadId);
  }

  /**
   * Selects the project and channel of a place a person opened, such as a search result. Another place opened while
   * the reads run supersedes this one, and so does another channel selected after this one selected its channel; the
   * project selection before that may itself select a remembered channel, which this navigation then replaces.
   *
   * @param target - The project and channel to show.
   * @returns A check of whether this navigation is still the current one, for the steps that follow.
   */
  private async openPlaceChannel(
    target: Pick<ChatReviewQueueItemRead, "projectId" | "channelId">,
  ): Promise<() => boolean> {
    const navigation = ++this.placeNavigationRequest;
    const isNewest = () => navigation === this.placeNavigationRequest;
    this.messageAnchorId = null;
    await this.projects.selectProject(target.projectId);
    if (!isNewest()) return isNewest;
    await this.loadProjectChannels(target.projectId);
    if (!isNewest()) return isNewest;
    const selection = this.selectChannel(target.channelId);
    const channelRequest = this.channelSelectionRequest;
    await selection;
    return () => isNewest() && channelRequest === this.channelSelectionRequest;
  }


  /**
   * Rereads the vault-wide review queue and resolves once the read settled; a failure sets `reviewQueueError`.
   *
   * @param claim The reader and native change notice that asked for the read, so the notice's other readers share it.
   */
  reloadReviewQueue(claim: ChatReadClaim | null = null): Promise<void> {
    return shared.reviewQueue.refresh(claim);
  }

  /** Rereads the vault-wide review queue; overlapping requests from every pane and window reader coalesce. */
  private refreshReviewQueue(claim: ChatReadClaim | null = null): void {
    void shared.reviewQueue.refresh(claim);
  }

  async archiveChannel(channel: ChatChannelRead): Promise<void> {
    return this.channelNavigationController.archive(channel);
  }

  async restoreChannel(channel: ChatChannelRead): Promise<void> {
    return this.channelNavigationController.restore(channel);
  }

  /** Deletes an archived channel and everything posted in it. */
  async deleteChannel(channel: ChatChannelRead): Promise<void> {
    return this.channelNavigationController.delete(channel);
  }

  openChannelArchive(): void {
    this.channelNavigationController.openArchive(this.projects.selectedProjectId);
  }

  /** Leaves the archive for the shown conversation, or for a channel restored there when none is shown. */
  async closeChannelArchive(): Promise<void> {
    this.channelNavigationController.closeArchive();
    const projectId = this.projects.selectedProjectId;
    if (this.selectedTarget !== null || this.selectedThreadId !== null || projectId === null) return;
    const channel = this.initialChannel(projectId);
    if (channel) await this.selectChannel(channel.id);
  }

  async saveProvider(configuration: ProviderInstanceConfig): Promise<ProviderInstanceRead | null> {
    return this.configurationController.saveProvider(configuration);
  }

  async confirmProviderRuntime(instanceId: ProviderInstanceId): Promise<ProviderInstanceRead | null> {
    return this.configurationController.confirmProviderRuntime(instanceId);
  }

  async testProvider(configuration: ProviderInstanceConfig): Promise<ProviderSetupTestRead | null> {
    return this.configurationController.testProvider(configuration);
  }

  async probeProvider(instanceId: ProviderInstanceId): Promise<ProviderProbeResult> {
    return this.configurationController.probeProvider(instanceId);
  }

  /** Rereads a provider's plan limits when they are missing or out of date; see the configuration controller. */
  refreshStaleProviderLimits(provider: ProviderInstanceRead): void {
    this.configurationController.refreshStaleProviderLimits(provider);
  }

  async refreshAllProviders(): Promise<ProviderRefreshResult> {
    return this.configurationController.refreshAllProviders();
  }

  async setProviderEnabled(instanceId: ProviderInstanceId, enabled: boolean): Promise<void> {
    return this.configurationController.setProviderEnabled(instanceId, enabled);
  }

  async removeProvider(instanceId: ProviderInstanceId): Promise<RemoveProviderResult> {
    return this.configurationController.removeProvider(instanceId);
  }

  async refreshModels(instanceId: ProviderInstanceId): Promise<void> {
    return this.configurationController.refreshModels(instanceId);
  }

  async updateBehavior(behavior: ChatBehaviorPreferences): Promise<void> {
    return this.configurationController.updateBehavior(behavior);
  }

  async addExternalWorkingFolder(
    request: CreateProjectWorkingFolderRequest,
    pickerTitle: string,
  ): Promise<ProjectWorkingFolderRead | null> {
    const workingFolder = await this.configurationController.addExternalWorkingFolder(
      request,
      pickerTitle,
    );
    if (!workingFolder) return null;
    this.selectWorkingFolder(workingFolder.workingFolder.id);
    return workingFolder;
  }

  async locateWorkingFolder(workingFolderId: ProjectWorkingFolderId, pickerTitle: string): Promise<void> {
    return this.configurationController.locateWorkingFolder(workingFolderId, pickerTitle);
  }

  async rebindWorkingFolder(workingFolderId: ProjectWorkingFolderId, pickerTitle: string): Promise<void> {
    return this.configurationController.rebindWorkingFolder(workingFolderId, pickerTitle);
  }

  async unbindWorkingFolder(workingFolderId: ProjectWorkingFolderId): Promise<void> {
    return this.configurationController.unbindWorkingFolder(workingFolderId);
  }

  async openWorkingFolder(workingFolderId: ProjectWorkingFolderId): Promise<void> {
    return this.configurationController.openWorkingFolder(workingFolderId);
  }

  async recreateManagedWorkingFolder(workingFolderId: ProjectWorkingFolderId): Promise<void> {
    return this.configurationController.recreateManagedWorkingFolder(workingFolderId);
  }

  async renameWorkingFolder(workingFolderId: ProjectWorkingFolderId, displayName: string): Promise<void> {
    return this.configurationController.renameWorkingFolder(workingFolderId, displayName);
  }

  async archiveWorkingFolder(workingFolderId: ProjectWorkingFolderId): Promise<void> {
    return this.configurationController.archiveWorkingFolder(workingFolderId);
  }

  async restoreWorkingFolder(workingFolderId: ProjectWorkingFolderId): Promise<void> {
    return this.configurationController.restoreWorkingFolder(workingFolderId);
  }

  async removeWorkingFolder(workingFolderId: ProjectWorkingFolderId): Promise<void> {
    await this.configurationController.removeWorkingFolder(workingFolderId);
    if (this.selectedWorkingFolderId === workingFolderId) {
      this.selectedWorkingFolderId = null;
      await this.syncProjectSelection(this.projects.selectedProjectId);
    }
  }

  async setWorkingFolderProviderPreference(workingFolderId: ProjectWorkingFolderId, instanceId: ProviderInstanceId | null): Promise<void> {
    return this.configurationController.setWorkingFolderProviderPreference(
      workingFolderId,
      instanceId,
    );
  }

  /** Show a project's newly saved primary working folder when this pane's channel belongs to that project. */
  adoptProjectPrimaryWorkingFolder(primary: ChatProjectPrimaryWorkingFolderRead): void {
    if (this.selectedChannel?.projectId !== primary.projectId) return;
    this.primaryWorkingFolder = primary;
    this.selectedWorkingFolderId = primary.workingFolderId;
  }

  selectWorkingFolder(workingFolderId: ProjectWorkingFolderId): void {
    this.selectedWorkingFolderId = workingFolderId;
    this.selectedExecutionEnvironmentId = null;
    const projectId = this.selectedWorkingFolder?.workingFolder.projectId;
    if (projectId) {
      void this.projects.selectProject(projectId);
      if (this.owner) void workingFolderApi.rememberProjectWorkingFolder(projectId, workingFolderId);
    }
    this.selectThread(null);
    this.composerRuntimeController.ensureDraftThread(workingFolderId);
  }

  selectThread(threadId: ChatThreadId | null): void {
    if (threadId !== this.selectedThreadId) {
      this.timelineController.clear();
    }
    this.selectedThreadId = threadId;
    if (threadId) {
      void chatApi.readChatThreadExecutionEnvironment(threadId)
        .then((environmentId) => {
          if (this.selectedThreadId === threadId) this.selectedExecutionEnvironmentId = environmentId;
        })
        .catch(() => undefined);
    } else {
      this.selectedExecutionEnvironmentId = null;
    }
    const thread = this.selectedThread;
    if (thread) {
      if (thread.workingFolderId === null || thread.scratchGenerationId !== null) {
        throw new Error("Private scratch threads cannot be opened as direct agent threads");
      }
      this.selectedWorkingFolderId = thread.workingFolderId;
      void this.projects.selectProject(thread.projectId);
      if (this.owner) void workingFolderApi.rememberProjectWorkingFolder(thread.projectId, thread.workingFolderId);
    }
    if (this.selectedWorkingFolderId) {
      void this.composerRuntimeController.bind(
        this.selectedWorkingFolderId,
        threadId,
        composerSeedForThread(thread),
      ).catch(() => undefined);
    }
    if (this.owner) {
      void chatApi.setLastSelectedChatThread(threadId).catch((error) => {
        console.error("Failed to persist selected Chat thread", error);
      });
    }
    if (threadId) void this.loadTimeline(threadId).catch(() => undefined);
    if (threadId) void this.refreshInteraction(threadId).catch(() => undefined);
    else this.interaction = null;
  }

  selectThreadShell(thread: ChatThreadShellRead): void {
    if (thread.workingFolderId === null || thread.scratchGenerationId !== null) {
      throw new Error("Private scratch threads cannot be opened as direct agent threads");
    }
    this.threadCollectionController.upsert(thread);
    this.selectThread(thread.id);
  }

  async loadOlderTimeline(selectedSequence: number | null = null): Promise<void> {
    return this.timelineController.loadOlder(selectedSequence);
  }

  async startNewChannelSession(): Promise<void> {
    if (!this.selectedWorkingFolderId) return;
    this.selectedThreadId = null;
    this.selectedExecutionEnvironmentId = null;
    this.composerRuntimeController.ensureDraftThread(this.selectedWorkingFolderId);
    this.interaction = null;
    await this.composerRuntimeController.bind(
      this.selectedWorkingFolderId,
      null,
      null,
    );
  }

  newDraft(workingFolderId: ProjectWorkingFolderId): void {
    this.selectWorkingFolder(workingFolderId);
  }

  discardDraft(): void {
    this.composerRuntimeController.discardDraft();
  }

  setComposerText(text: string): void { this.composerRuntimeController.setText(text); }
  setComposerRichContent(text: string, richContent: VersionedJson): void { this.composerRuntimeController.setRichContent(text, richContent); }
  setComposerAttachments(attachmentIds: string[]): void { this.composerRuntimeController.setAttachments(attachmentIds); }
  setExecutionEnvironment(environmentId: string | null): void { this.selectedExecutionEnvironmentId = environmentId; }
  setComposerMentions(mentions: ChatDraftMention[]): void { this.composerRuntimeController.setMentions(mentions); }
  setComposerProvider(instanceId: ProviderInstanceId | null): void { this.composerRuntimeController.setProvider(instanceId); }
  setComposerModel(selection: VersionedJson | null): void { this.composerRuntimeController.setModel(selection); }
  setComposerModes(safety: SafetyMode | null, interaction: InteractionMode | null): void { this.composerRuntimeController.setModes(safety, interaction); }
  markComposerSent(): void { this.composerRuntimeController.markSent(); }
  dismissComposerChangedElsewhere(): void { this.composerRuntimeController.dismissChangedElsewhere(); }
  flushComposer(): Promise<void> { return this.composerRuntimeController.flush(); }
  refreshInteraction(threadId = this.selectedThreadId): Promise<void> { return this.composerRuntimeController.refreshInteraction(threadId); }
  sendComposer(options: ChatComposerSendOptions = {}): Promise<void> { return this.composerRuntimeController.send(options); }
  /** Sends a turn in the selected thread with its own configuration, leaving the composer untouched. */
  sendThreadTurn(prompt: string): Promise<ChatThreadTurnRef> { return this.composerRuntimeController.sendThreadTurn(prompt); }
  retryFailedSend(): Promise<void> { return this.composerRuntimeController.retryFailedSend(); }
  editFailedSend(): Promise<void> { return this.composerRuntimeController.editFailedSend(); }
  changeProviderAfterFailure(): Promise<void> { return this.composerRuntimeController.changeProviderAfterFailure(); }
  forkComposerWithProvider(providerInstanceId: ProviderInstanceId): Promise<void> { return this.composerRuntimeController.forkWithProvider(providerInstanceId); }
  steerComposer(): Promise<void> { return this.composerRuntimeController.steer(); }
  queueComposer(): Promise<void> { return this.composerRuntimeController.queue(); }
  cancelQueuedFollowup(): Promise<void> { return this.composerRuntimeController.cancelQueuedFollowup(); }
  editQueuedFollowup(): Promise<void> { return this.composerRuntimeController.editQueuedFollowup(); }
  stop(force = false): Promise<void> { return this.composerRuntimeController.stop(force); }
  /** Resolves the open approval `pending`; `remember` also records its offered rule, so matching requests in the channel are allowed without asking. */
  resolveApproval(pending: import("$lib/chat/contracts").ChatPendingRequestRead, decision: import("$lib/chat/contracts").ApprovalDecision, remember = false): Promise<void> { return this.composerRuntimeController.resolveApproval(pending, decision, remember); }
  /** Answers the open user input request `pending`. */
  resolveUserInput(pending: import("$lib/chat/contracts").ChatPendingRequestRead, answers: UserInputAnswer[]): Promise<void> { return this.composerRuntimeController.resolveUserInput(pending, answers); }
  importComposerImages(files: File[]): Promise<void> { return this.composerRuntimeController.importImages(files); }
  pickComposerImages(title: string): Promise<void> { return this.composerRuntimeController.pickImages(title); }
  importComposerTextSnippet(text: string, displayName: string): Promise<void> { return this.composerRuntimeController.importTextSnippet(text, displayName); }
  removeComposerAttachment(attachmentId: string): void { this.composerRuntimeController.removeAttachment(attachmentId); }

  /**
   * Queues a native change to one thread for the next frame. Without a notification, as after a checkpoint restore
   * this window ran, everything the thread shows rereads.
   */
  async handleNativeChange(threadId: string, notification: ChatChangeNotification | null = null): Promise<void> {
    await this.nativeChanges.push(
      threadId,
      notification ? nativeChangeFromNotification(notification) : fullNativeChange(),
    );
  }

  private async refreshNativeChange(threadId: string, change: ChatNativeChange): Promise<void> {
    const plan = planNativeRefresh(
      change,
      threadId === this.selectedThreadId,
      this.lastNativeSequences.get(threadId) ?? null,
    );
    if (change.sequence !== null) {
      this.lastNativeSequences.set(threadId, Math.max(change.sequence, this.lastNativeSequences.get(threadId) ?? 0));
    }
    if (plan.shell) {
      const thread = await chatApi.readChatThreadShell(threadId);
      if (thread.workingFolderId !== null && thread.scratchGenerationId === null) {
        this.threadCollectionController.upsert(thread);
      }
    }
    if (plan.organizational) {
      await this.handleOrganizationChange(
        change.sequence === null ? null : chatChangeKey({ threadId, sequence: change.sequence }),
      );
    }
    if (threadId !== this.selectedThreadId) return;
    if (plan.timeline) await this.timelineController.refreshLatest(threadId);
    if (plan.interaction) await this.refreshInteraction(threadId);
  }

  /**
   * Rereads the review queue, push request states, the open channel, and the open reply thread after organizational rows changed natively.
   *
   * @param changeKey The native change notice that reported the change, so the window's other readers of the review queue share one read.
   */
  async handleOrganizationChange(changeKey: ChatChangeKey | null = null): Promise<void> {
    this.organizationalController.pushRequestsVersion += 1;
    this.organizationalController.agentSettingsVersion += 1;
    this.refreshReviewQueue(chatReadClaim(changeKey, "chat-store"));
    const channelId = this.selectedChannelId;
    if (channelId) await this.loadChannelMessages(channelId, true);
    if (this.openReplyThreadId) await this.loadReplyThread(this.openReplyThreadId, true);
  }

  private publishChannelChange(channelId: ChatChannelId | null): void {
    if (channelId) this.publishChanges({ channelIds: [channelId] });
  }

  /** Tells other windows and this window's other panes which Chat records this pane changed. */
  private publishChanges(ids: ChatChangeIds): void {
    const changes = chatWindowChanges(ids);
    publishChatChanges(changes);
    paneStores.notifyOthers(this, changes);
  }

  /** Rereads what another pane of this window changed. Receiving never publishes, so panes do not echo each other. */
  refreshFromOtherPane(changes: ChatWindowChanges): void {
    void this.refreshFromOtherWindow(changes).catch((error: unknown) => {
      console.error("Chat refresh from another pane failed", error);
    });
  }

  /** Starts receiving Chat changes from other windows once per store. */
  private listenForOtherWindows(): void {
    if (this.otherWindowListening) return;
    this.otherWindowListening = true;
    void listenForChatChanges((changes) => {
      void this.refreshFromOtherWindow(changes).catch((error: unknown) => {
        console.error("Chat refresh from another window failed", error);
      });
    }).catch((error: unknown) => {
      this.otherWindowListening = false;
      console.error("Chat could not listen for other windows", error);
    });
  }

  /**
   * Starts rereading Chat rows that enrolled devices changed through sync, and settings after a turn changed a
   * provider's last use or plan limits, once per store. Pane stores live as long as
   * the WebView, so the listeners are never removed and end with it.
   */
  private listenForSync(): void {
    if (this.syncListening) return;
    this.syncListening = true;
    const refresh = () => {
      void this.refreshFromSync().catch((error: unknown) => {
        console.error("Chat refresh after sync failed", error);
      });
    };
    onChatSyncChanged(refresh);
    // Finishing or discarding a private conversation changes which channels exist and who reads them.
    void onCollaborationChanged(refresh).catch((error: unknown) => {
      console.error("Chat could not listen for collaboration changes", error);
    });
    void listenForChatSyncChanges(refresh).catch((error: unknown) => {
      console.error("Chat could not listen for changes other windows made outside Chat", error);
    });
    void chatApi.listenForScheduledChatDispatch((dispatch) => {
      if (!this.loaded) return;
      void this.organizationalController.applyDispatch(dispatch).catch((error: unknown) => {
        console.error("Chat refresh after sending scheduled messages failed", error);
      });
    }).catch((error: unknown) => {
      console.error("Chat could not listen for sent scheduled messages", error);
    });
    // A catch-up applies a burst of notices; the first rereads at once and the rest fold into one more reread.
    const refreshReplicated = coalesceRefresh(() => this.refreshFromSync(), (error: unknown) => {
      console.error("Chat refresh after sync failed", error);
    });
    void listenSyncApplied((tables) => {
      if (tables.some((table) => CHAT_SYNC_TABLES.includes(table))) refreshReplicated();
      else if (this.owner && this.loaded && tables.includes(CHAT_PROVIDER_STATUS_SYNC_TABLE)) {
        void this.refreshAgents().catch((error: unknown) => {
          console.error("Chat could not reread agents after an enrolled desktop shared its providers", error);
        });
      }
    }).catch((error: unknown) => {
      console.error("Chat could not listen for sync", error);
    });
    if (!this.owner) return;
    // The window's primary store owns the shared settings, so one listener per window rereads them.
    void chatApi.listenForProviderActivity(() => {
      void this.configurationController.refreshSettings().catch((error: unknown) => {
        console.error("Chat settings refresh after provider activity failed", error);
      });
    }).catch((error: unknown) => {
      console.error("Chat could not listen for provider activity", error);
    });
  }

  /**
   * Rereads channels, agents, and the open conversation after sync changed Chat rows. Sync names tables, not
   * rows, so this rereads what the pane shows. Receiving never publishes, so windows do not echo each other.
   */
  private async refreshFromSync(): Promise<void> {
    if (!this.loaded) return;
    const vaultGeneration = this.vaultGeneration;
    const isCurrentVault = () => vaultGeneration === this.vaultGeneration;
    const shownChannelId = this.selectedChannelId;
    const shownProjectId = shownChannelId ? this.channelNavigationController.find(shownChannelId)?.projectId ?? null : null;
    const channels = await chatApi.listChatNavigationChannels();
    if (!isCurrentVault()) return;
    this.channelNavigationController.refreshNavigation(channels);
    await this.channelNavigationController.refreshArchived();
    if (!isCurrentVault()) return;
    this.refreshReviewQueue();
    if (this.owner) await this.refreshAgents();
    const channelId = this.selectedChannelId;
    if (!isCurrentVault() || !channelId) return;
    if (!this.channelNavigationController.find(channelId)) {
      // The shown channel is gone, such as a private channel discarded here, so the pane moves to its project's channel.
      if (channelId !== shownChannelId || shownProjectId === null) return;
      const next = this.initialChannel(shownProjectId);
      if (next) await this.selectChannel(next.id);
      else this.clearSelection();
      return;
    }
    this.organizationalController.scheduledMessagesVersion += 1;
    this.organizationalController.channelNotesVersion += 1;
    this.organizationalController.pushRequestsVersion += 1;
    this.organizationalController.agentSettingsVersion += 1;
    await this.loadChannelMessages(channelId, true);
    if (this.openReplyThreadId && isCurrentVault()) await this.loadReplyThread(this.openReplyThreadId, true);
  }

  /** Rereads what another window changed. Receiving never publishes, so windows do not echo each other. */
  private async refreshFromOtherWindow(changes: ChatWindowChanges): Promise<void> {
    const vaultGeneration = this.vaultGeneration;
    if (!this.loaded) return;
    const isCurrentVault = () => vaultGeneration === this.vaultGeneration;
    this.refreshReviewQueue();
    await Promise.all([
      ...[...changes.threadIds].map((threadId) => this.refreshThreadFromOtherWindow(threadId, isCurrentVault)),
      ...[...changes.channelIds].map((channelId) => this.refreshChannelFromOtherWindow(channelId, isCurrentVault)),
    ]);
    const channelId = this.selectedChannelId;
    if (!isCurrentVault() || !channelId || !changes.channelIds.has(channelId)) return;
    this.organizationalController.scheduledMessagesVersion += 1;
    this.organizationalController.channelNotesVersion += 1;
    this.organizationalController.pushRequestsVersion += 1;
    this.organizationalController.agentSettingsVersion += 1;
    await this.loadChannelMessages(channelId, true);
    if (this.openReplyThreadId && isCurrentVault()) await this.loadReplyThread(this.openReplyThreadId, true);
  }

  private async refreshThreadFromOtherWindow(threadId: ChatThreadId, isCurrentVault: () => boolean): Promise<void> {
    try {
      const thread = await chatApi.readChatThreadShell(threadId);
      if (!isCurrentVault()) return;
      if (thread.workingFolderId !== null && thread.scratchGenerationId === null) {
        this.threadCollectionController.upsert(thread);
      }
    } catch (error: unknown) {
      if (chatErrorCode(error) !== "not_found") throw error;
      if (isCurrentVault()) this.threadCollectionController.remove(threadId);
    }
  }

  private async refreshChannelFromOtherWindow(channelId: ChatChannelId, isCurrentVault: () => boolean): Promise<void> {
    try {
      const channel = await chatApi.readChatChannel(channelId);
      if (isCurrentVault()) this.channelNavigationController.upsert(channel);
    } catch (error: unknown) {
      if (chatErrorCode(error) !== "not_found") throw error;
      if (isCurrentVault()) await this.channelNavigationController.removeDeleted(channelId);
    }
  }

  async renameThread(thread: ChatThreadShellRead, title: string): Promise<void> {
    return this.threadCollectionController.rename(thread, title);
  }

  async setThreadRead(thread: ChatThreadShellRead, read: boolean): Promise<void> {
    return this.threadCollectionController.setRead(thread, read);
  }

  async forkThread(thread: ChatThreadShellRead, title: string): Promise<void> {
    return this.threadCollectionController.fork(thread, title);
  }

  async archiveThread(thread: ChatThreadShellRead): Promise<void> {
    return this.threadCollectionController.archive(thread);
  }

  async restoreThread(thread: ChatThreadShellRead): Promise<void> {
    return this.threadCollectionController.restore(thread);
  }

  async deleteThread(thread: ChatThreadShellRead): Promise<void> {
    return this.threadCollectionController.delete(thread);
  }

  private async restoreSelection(settings: ChatSettingsRead): Promise<void> {
    const remembered = settings.configuration.behavior.restoreLastSelectedThread
      ? settings.lastSelectedThreadId
      : null;
    if (remembered && ![...this.activeThreads, ...this.archivedThreads].some((thread) => thread.id === remembered)) {
      try {
        const restored = await chatApi.readChatThreadShell(remembered);
        if (restored.workingFolderId !== null && restored.scratchGenerationId === null) {
          this.threadCollectionController.upsert(restored);
        }
      } catch (error: unknown) {
        console.warn("Remembered Chat thread could not be restored", error);
      }
    }
    if (remembered && [...this.activeThreads, ...this.archivedThreads].some((thread) => thread.id === remembered)) {
      this.selectedThreadId = remembered;
      this.selectedWorkingFolderId = this.selectedThread?.workingFolderId ?? null;
      const selectedThread = this.selectedThread;
      if (selectedThread) await this.projects.selectProject(selectedThread.projectId);
      void this.loadTimeline(remembered).catch(() => undefined);
      return;
    }
    if (this.selectedWorkingFolderId && this.workingFolders.some((entry) => (
      entry.workingFolder.id === this.selectedWorkingFolderId
        && entry.workingFolder.projectId === this.projects.selectedProjectId
    ))) return;
    this.selectedThreadId = null;
    const projectId = this.projects.selectedProjectId;
    const rememberedFolderId = projectId && localExecutionAvailable
      ? await workingFolderApi.lastProjectWorkingFolder(projectId)
      : null;
    const selected = projectId
      ? preferredProjectWorkingFolder(this.workingFolders, projectId, rememberedFolderId)
      : null;
    this.selectedWorkingFolderId = selected?.workingFolder.id ?? null;
  }

  async loadChannelMessages(channelId: ChatChannelId, force = false): Promise<void> {
    return this.communicationController.loadChannel(channelId, force);
  }

  async loadOlderChannelMessages(): Promise<void> {
    return this.communicationController.loadOlderChannel();
  }

  async loadReplyThread(replyThreadId: ChatReplyThreadId, force = false): Promise<void> {
    await this.communicationController.loadReplyThread(replyThreadId, force);
    void this.refreshSelectedChannelAfterThreadRead();
  }

  /**
   * Rereads the selected channel after a reply thread was read, when its row still counts new replies or marks an
   * unseen failure, since reading the thread may have cleared them.
   */
  private async refreshSelectedChannelAfterThreadRead(): Promise<void> {
    const channel = this.selectedChannel;
    if (!channel || (channel.unreadReplyCount === 0 && !channel.unseenFailure)) return;
    const vaultGeneration = this.vaultGeneration;
    try {
      const updated = await chatApi.readChatChannel(channel.id);
      if (this.vaultGeneration !== vaultGeneration) return;
      this.channelNavigationController.upsert(updated);
      this.publishChanges({ channelIds: [updated.id] });
    } catch (error: unknown) {
      console.error(`Could not refresh #${channel.name} after reading a reply thread`, error);
    }
  }

  async loadOlderReplyThreadMessages(): Promise<void> {
    return this.communicationController.loadOlderReplyThread();
  }

  private async loadTimeline(
    threadId: ChatThreadId,
    cursor: string | null = null,
    prepend = false,
    selectedSequence: number | null = null,
  ): Promise<void> {
    return this.timelineController.load(threadId, cursor, prepend, selectedSequence);
  }
}

const stores: Partial<Record<WorkspacePaneScope, ChatStore>> = {};

function storeFor(scope: WorkspacePaneScope): ChatStore {
  return stores[scope] ??= new ChatStore(scope);
}

/** The primary pane's Chat store, which app-wide flows such as settings and notifications use. */
export function getChat(): ChatStore {
  return storeFor("primary");
}

/** The Chat store a split pane scope shows through. */
export function getChatStore(scope: WorkspacePaneScope): ChatStore {
  return storeFor(scope);
}

/** The Chat store of the calling view's split pane. Call during component initialization. */
export function useChat(): ChatStore {
  return storeFor(getWorkspacePaneScope());
}

/** Invalidates every pane's Chat state and the shared Chat state before prewarming another vault. */
export function resetChatForVault(): void {
  for (const store of paneStores.all()) store.resetPaneForVault();
  localChatParticipant.clear();
  shared.providerDiscoveryStarted = false;
  shared.resetAgents();
  shared.configuration.reset();
  shared.reviewQueue.reset();
  chatPanelVisibility.clear();
}

/** Show a project's newly saved primary working folder in every pane whose channel belongs to that project. */
export function adoptChatProjectPrimaryWorkingFolder(primary: ChatProjectPrimaryWorkingFolderRead): void {
  for (const store of paneStores.all()) store.adoptProjectPrimaryWorkingFolder(primary);
}
