import * as chatApi from "$lib/api/chat";
import type {
  ChatChannelId,
  ChatChannelRead,
  CreateChatChannelRequest,
} from "$lib/chat/contracts";
import { chatErrorMessage } from "$lib/chat/error-presentation";
import { translate } from "$lib/i18n/translator.svelte";
import { getConfigKey, setConfigKey } from "$lib/vault/config";

const SHOW_ARCHIVED_IN_PICKERS_CONFIG_KEY = "chatSidebar.showArchivedInPickers";

export interface ChatChannelNavigationControllerOptions {
  currentProjectId: () => string | null;
  selectedChannelId: () => ChatChannelId | null;
  selectChannel: (channelId: ChatChannelId) => Promise<void>;
  /** Shows no channel, once the shown one left a project with no other active channel. */
  clearSelection: () => void;
  /** Called after this window changed a channel, so other windows can refresh it. */
  onChanged: (channelId: ChatChannelId) => void;
}

/** The projects whose channels navigation holds, and the read adding more. Replaced whole when the listing is. */
interface NavigationCoverage {
  projectIds: Set<string>;
  request: Promise<void> | null;
}

/** Owns project channel collections, archive loading, and channel mutations. */
export class ChatChannelNavigationController {
  activeChannels = $state<ChatChannelRead[]>([]);
  archivedChannels = $state<ChatChannelRead[]>([]);
  archivedChannelsLoading = $state(false);
  archivedChannelsError = $state<string | null>(null);
  channelsLoading = $state(true);
  archiveOpen = $state(false);
  /** The picker eye choice once set this session; until then the saved choice applies. */
  private showArchivedInPickersChoice = $state<boolean | null>(null);

  private navigationChannels = $state.raw<ChatChannelRead[]>([]);
  private coverage: NavigationCoverage = { projectIds: new Set(), request: null };
  /** Archived channels per project for pickers, independent of the current project archive view. */
  private archivedNavigation = $state<Record<string, ChatChannelRead[]>>({});
  private archivedNavigationRequests = new Map<string, Promise<void>>();
  private loadRequest = 0;
  private archivedRequest = 0;
  private archivedProjectId: string | null = null;
  /** The project whose active channels `activeChannels` holds, or null while none was read. */
  private loadedProjectId = $state<string | null>(null);

  constructor(private readonly options: ChatChannelNavigationControllerOptions) {}

  /** Whether channel pickers list archived channels after the active ones, kept until the user turns it off. */
  get showArchivedInPickers(): boolean {
    return this.showArchivedInPickersChoice
      ?? getConfigKey<unknown>(SHOW_ARCHIVED_IN_PICKERS_CONFIG_KEY, undefined) === true;
  }

  set showArchivedInPickers(show: boolean) {
    if (this.showArchivedInPickers === show) return;
    this.showArchivedInPickersChoice = show;
    setConfigKey(SHOW_ARCHIVED_IN_PICKERS_CONFIG_KEY, show || undefined);
  }

  /** Whether the active channels of `projectId` were read and there are none. */
  hasNoActiveChannels(projectId: string): boolean {
    return this.loadedProjectId === projectId && this.activeChannels.length === 0;
  }

  reset(): void {
    this.loadRequest += 1;
    this.loadedProjectId = null;
    this.replaceNavigation([]);
    this.activeChannels = [];
    this.archivedChannels = [];
    this.archivedProjectId = null;
    this.abandonArchivedLoad();
    this.archivedChannelsError = null;
    this.channelsLoading = true;
    this.archiveOpen = false;
    this.clearArchivedNavigation();
  }

  hydrateNavigation(channels: ChatChannelRead[]): void {
    this.replaceNavigation(channels);
    this.loadedProjectId = null;
    this.activeChannels = [];
    this.archivedChannels = [];
    this.archivedProjectId = null;
    this.abandonArchivedLoad();
    this.archivedChannelsError = null;
    this.clearArchivedNavigation();
  }

  /**
   * Lists the channels of any of `projectIds` navigation has not read yet, such as a project created after Chat loaded,
   * whose default channel the read creates. A project read once is not read again, even when it has no active channel.
   */
  async ensureProjects(projectIds: readonly string[]): Promise<void> {
    const coverage = this.coverage;
    if (coverage.request) await coverage.request.catch(() => undefined);
    if (coverage !== this.coverage) return;
    const missing = new Set(projectIds.filter((projectId) => !coverage.projectIds.has(projectId)));
    if (missing.size === 0) return;
    if (coverage.request) return this.ensureProjects(projectIds);
    const request = chatApi.listChatNavigationChannels()
      .then((channels) => {
        if (coverage !== this.coverage) return;
        this.mergeNavigation(channels.filter((channel) => missing.has(channel.projectId)));
        for (const projectId of missing) coverage.projectIds.add(projectId);
      })
      .finally(() => {
        coverage.request = null;
      });
    coverage.request = request;
    return request;
  }

  /** Archived channels of a project known to pickers, sorted by name; empty until loaded. */
  archivedChannelsForProject(projectId: string): ChatChannelRead[] {
    const channels = new Map(
      (this.archivedNavigation[projectId] ?? []).map((channel) => [channel.id, channel]),
    );
    if (this.archivedProjectId === projectId) {
      for (const channel of this.archivedChannels) channels.set(channel.id, channel);
    }
    return [...channels.values()].sort(compareChannels);
  }

  /** Load the archived channels of any project once for pickers; later calls reuse the result. */
  loadArchivedForPicker(projectId: string): Promise<void> {
    if (this.archivedNavigation[projectId]) return Promise.resolve();
    const pending = this.archivedNavigationRequests.get(projectId);
    if (pending) return pending;
    const request = chatApi.listChatChannels(projectId, true)
      .then((channels) => {
        if (this.archivedNavigationRequests.get(projectId) !== request) return;
        this.archivedNavigation = { ...this.archivedNavigation, [projectId]: channels };
      })
      .finally(() => {
        if (this.archivedNavigationRequests.get(projectId) === request) {
          this.archivedNavigationRequests.delete(projectId);
        }
      });
    this.archivedNavigationRequests.set(projectId, request);
    return request;
  }

  channelsForProject(projectId: string): ChatChannelRead[] {
    const channels = new Map(
      this.navigationChannels
        .filter((channel) => channel.projectId === projectId)
        .map((channel) => [channel.id, channel]),
    );
    for (const channel of this.activeChannels) {
      if (channel.projectId === projectId) channels.set(channel.id, channel);
    }
    return [...channels.values()].sort(compareChannels);
  }

  /**
   * A channel this pane holds, of any project: the shown project's listings first, then the active channels of every
   * project navigation has read, then the archives read for pickers.
   */
  find(channelId: ChatChannelId): ChatChannelRead | null {
    return [...this.activeChannels, ...this.archivedChannels]
      .find((channel) => channel.id === channelId)
      ?? this.navigationChannels.find((channel) => channel.id === channelId)
      ?? Object.values(this.archivedNavigation).flat().find((channel) => channel.id === channelId)
      ?? null;
  }

  /** Whether `activeChannels` holds the active channels of `projectId`. */
  hasLoadedProject(projectId: string): boolean {
    return this.loadedProjectId === projectId;
  }

  async loadProject(projectId: string): Promise<boolean> {
    const request = ++this.loadRequest;
    this.channelsLoading = true;
    this.loadedProjectId = null;
    this.activeChannels = [];
    this.archivedChannels = [];
    this.archivedProjectId = null;
    this.abandonArchivedLoad();
    this.archivedChannelsError = null;
    if (this.archiveOpen && this.options.currentProjectId() === projectId) void this.loadArchived(projectId).catch(() => undefined);
    try {
      const cached = this.channelsForProject(projectId);
      const active = cached.length > 0
        ? cached
        : await chatApi.listChatChannels(projectId, false);
      if (request !== this.loadRequest) return false;
      this.activeChannels = active;
      this.loadedProjectId = projectId;
      if (cached.length === 0) this.mergeNavigation(active);
      this.coverage.projectIds.add(projectId);
      return true;
    } finally {
      if (request === this.loadRequest) this.channelsLoading = false;
    }
  }

  async loadArchived(projectId: string): Promise<void> {
    if (this.archivedProjectId === projectId) return;
    const request = ++this.archivedRequest;
    this.archivedChannelsLoading = true;
    this.archivedChannelsError = null;
    try {
      const archived = await chatApi.listChatChannels(projectId, true);
      if (!this.isCurrentArchivedRequest(request, projectId)) return;
      this.archivedChannels = archived;
      this.archivedProjectId = projectId;
    } catch (error: unknown) {
      if (this.isCurrentArchivedRequest(request, projectId)) {
        this.archivedChannelsError = chatErrorMessage(
          error,
          translate("chatErrors.actions.loadArchivedChannels"),
        );
      }
      throw error;
    } finally {
      if (request === this.archivedRequest) this.archivedChannelsLoading = false;
    }
  }

  /** Whether archive request `request` is still the latest one and its project is still shown. */
  private isCurrentArchivedRequest(request: number, projectId: string): boolean {
    return request === this.archivedRequest && this.options.currentProjectId() === projectId;
  }

  /** Abandon any archive listing in flight, since what it would fill was cleared. */
  private abandonArchivedLoad(): void {
    this.archivedRequest += 1;
    this.archivedChannelsLoading = false;
  }

  /** Lists and selects a channel another command created, such as a private channel founded through collaboration. */
  async adopt(channel: ChatChannelRead): Promise<void> {
    this.commit(channel);
    await this.options.selectChannel(channel.id);
  }

  async create(request: CreateChatChannelRequest): Promise<ChatChannelRead> {
    const channel = await chatApi.createChatChannel(request);
    this.commit(channel);
    await this.options.selectChannel(channel.id);
    return channel;
  }

  async updateDetails(
    channel: ChatChannelRead,
    name: string,
    topic: string,
  ): Promise<ChatChannelRead> {
    const updated = await chatApi.updateChatChannelDetails({
      channelId: channel.id,
      name,
      topic,
      expectedRevision: channel.revision,
    });
    this.commit(updated);
    return updated;
  }

  async archive(channel: ChatChannelRead): Promise<void> {
    const archived = await chatApi.archiveChatChannel(channel.id, channel.revision);
    this.commit(archived);
    await this.leave(channel.id);
  }

  async restore(channel: ChatChannelRead): Promise<void> {
    this.commit(await chatApi.restoreChatChannel(channel.id, channel.revision));
  }

  /** Deletes an archived channel and moves the selection off it. */
  async delete(channel: ChatChannelRead): Promise<void> {
    await chatApi.deleteChatChannel(channel.id, channel.revision);
    this.options.onChanged(channel.id);
    await this.removeDeleted(channel.id);
  }

  /** Drops a deleted channel from every listing and moves the selection off it. */
  async removeDeleted(channelId: ChatChannelId): Promise<void> {
    this.remove(channelId);
    await this.leave(channelId);
  }

  /** Moves the selection off channel `channelId` when it is the shown one. */
  private async leave(channelId: ChatChannelId): Promise<void> {
    if (this.options.selectedChannelId() !== channelId) return;
    const fallback = this.activeChannels.find((entry) => entry.isDefault)
      ?? this.activeChannels[0];
    if (fallback) await this.options.selectChannel(fallback.id);
    else this.options.clearSelection();
  }

  openArchive(projectId: string | null): void {
    this.archiveOpen = true;
    if (projectId) void this.loadArchived(projectId).catch(() => undefined);
  }

  closeArchive(): void {
    this.archiveOpen = false;
  }

  /**
   * Replace the active channels with a fresh listing of every active channel, so channels deleted or archived outside
   * this window leave navigation. Loaded archives stay, since the listing does not include archived channels.
   */
  refreshNavigation(channels: readonly ChatChannelRead[]): void {
    this.replaceNavigation(channels.filter((channel) => !channel.archivedAt));
    const projectId = this.options.currentProjectId();
    this.activeChannels = this.navigationChannels
      .filter((channel) => channel.projectId === projectId)
      .sort(compareChannels);
    const activeIds = new Set(this.activeChannels.map((channel) => channel.id));
    this.archivedChannels = this.archivedChannels.filter((channel) => !activeIds.has(channel.id));
  }

  /** Rereads every archive already loaded, so channels deleted, archived, or restored elsewhere show as they are. */
  async refreshArchived(): Promise<void> {
    const shown = this.archivedProjectId;
    const request = this.archivedRequest;
    const picker = this.archivedNavigation;
    const projectIds = new Set([...(shown === null ? [] : [shown]), ...Object.keys(picker)]);
    await Promise.all([...projectIds].map(async (projectId) => {
      const channels = await chatApi.listChatChannels(projectId, true);
      if (projectId === shown && this.archivedProjectId === shown && this.isCurrentArchivedRequest(request, projectId)) {
        this.archivedChannels = channels;
      }
      if (this.archivedNavigation[projectId] && this.archivedNavigation[projectId] === picker[projectId]) {
        this.archivedNavigation = { ...this.archivedNavigation, [projectId]: channels };
      }
    }));
  }

  private remove(channelId: ChatChannelId): void {
    const without = (channels: ChatChannelRead[]) => channels.filter((entry) => entry.id !== channelId);
    this.navigationChannels = without(this.navigationChannels);
    this.activeChannels = without(this.activeChannels);
    this.archivedChannels = without(this.archivedChannels);
    this.archivedNavigation = Object.fromEntries(
      Object.entries(this.archivedNavigation).map(([projectId, channels]) => [projectId, without(channels)]),
    );
  }

  upsert(channel: ChatChannelRead): void {
    this.mergeNavigation([channel]);
    this.mergeArchivedNavigation(channel);
    if (channel.projectId !== this.options.currentProjectId()) return;
    const target = channel.archivedAt ? this.archivedChannels : this.activeChannels;
    const next = target.some((entry) => entry.id === channel.id)
      ? target.map((entry) => entry.id === channel.id ? channel : entry)
      : [...target, channel];
    if (channel.archivedAt) {
      this.activeChannels = this.activeChannels.filter((entry) => entry.id !== channel.id);
      this.archivedChannels = next.sort(compareChannels);
    } else {
      this.archivedChannels = this.archivedChannels.filter((entry) => entry.id !== channel.id);
      this.activeChannels = next.sort(compareChannels);
    }
  }

  private commit(channel: ChatChannelRead): void {
    this.upsert(channel);
    this.options.onChanged(channel.id);
  }

  /** Takes a whole listing, which covers every project it names a channel of. */
  private replaceNavigation(channels: ChatChannelRead[]): void {
    this.navigationChannels = channels;
    this.coverage = { projectIds: new Set(channels.map((channel) => channel.projectId)), request: null };
  }

  private mergeNavigation(channels: readonly ChatChannelRead[]): void {
    const byId = new Map(this.navigationChannels.map((channel) => [channel.id, channel]));
    for (const channel of channels) {
      if (channel.archivedAt) byId.delete(channel.id);
      else byId.set(channel.id, channel);
    }
    this.navigationChannels = [...byId.values()];
  }

  /** Keep a loaded picker archive in step with an archived, restored, or renamed channel. */
  private mergeArchivedNavigation(channel: ChatChannelRead): void {
    const loaded = this.archivedNavigation[channel.projectId];
    if (!loaded) return;
    const others = loaded.filter((entry) => entry.id !== channel.id);
    this.archivedNavigation = {
      ...this.archivedNavigation,
      [channel.projectId]: channel.archivedAt ? [...others, channel] : others,
    };
  }

  private clearArchivedNavigation(): void {
    this.archivedNavigation = {};
    this.archivedNavigationRequests.clear();
  }
}

function compareChannels(left: ChatChannelRead, right: ChatChannelRead): number {
  return left.name.localeCompare(right.name) || left.id.localeCompare(right.id);
}
