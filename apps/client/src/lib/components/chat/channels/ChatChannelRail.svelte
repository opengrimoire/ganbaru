<script lang="ts">
  import { onMount, tick, untrack, type Snippet } from "svelte";
  import { COMPACT_IDENTITY_ICON_SIZE, COMPACT_IDENTITY_ICON_STROKE_WIDTH } from "$lib/icon-sizing";
  import MobileSidebarPanel from "$lib/components/mobile/MobileSidebarPanel.svelte";
  import SharedBadge from "$lib/components/sharing/SharedBadge.svelte";
  import SharedWithMeSection from "$lib/components/sharing/SharedWithMeSection.svelte";
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import AppWindow from "@lucide/svelte/icons/app-window";
  import Archive from "@lucide/svelte/icons/archive";
  import Ban from "@lucide/svelte/icons/ban";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ChevronsLeft from "@lucide/svelte/icons/chevrons-left";
  import ChevronsRight from "@lucide/svelte/icons/chevrons-right";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderInput from "@lucide/svelte/icons/folder-input";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import Hash from "@lucide/svelte/icons/hash";
  import Lock from "@lucide/svelte/icons/lock";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import MessageSquarePlus from "@lucide/svelte/icons/message-square-plus";
  import Pencil from "@lucide/svelte/icons/pencil";
  import StickyNote from "@lucide/svelte/icons/sticky-note";
  import Plus from "@lucide/svelte/icons/plus";
  import Star from "@lucide/svelte/icons/star";
  import Trash2 from "@lucide/svelte/icons/trash";
  import UserRound from "@lucide/svelte/icons/user-round";
  import X from "@lucide/svelte/icons/x";
  import type { ChatChannelRead, ChatMessageSearchResultRead } from "$lib/chat/contracts";
  import { canStartPrivateConversation, listsAmongProjectChannels, type PrivateSetupReport } from "$lib/chat/private-conversations";
  import { channelAttentionMarker, channelUnreadBadge } from "$lib/chat/review-queue/model";
  import { chatParticipantDisplayName } from "$lib/chat/agents/participant-display";
  import {
    moveChatChannelToSection,
    normalizeChatSidebarSections,
    orderChatSidebarSections,
    readChatSidebarSections,
    reorderChatSidebarSections,
    saveChatSidebarSections,
    withChatSidebarSectionStarred,
    type ChatSidebarSection,
  } from "$lib/chat/channel-sections";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatShortcut, SIDEBAR_TOGGLE_SHORTCUT } from "$lib/keyboard-shortcuts";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { useChatPaneEvents } from "$lib/chat/pane-events";
  import { CHAT_OPEN_CHANNEL_NOTES_EVENT, type ChatOpenChannelNotesDetail } from "./channel-notes-panel-events";
  import { useChat, type ChatDirectConversationTarget } from "$lib/stores/chat.svelte";
  import { getChatSidebarOrder } from "$lib/stores/chat/sidebar-order.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { openPlaceInTab } from "$lib/stores/place-opener";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";
  import { openInNewTabIntent, preventMiddleClickAutoscroll, type OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";
  import { overflowTooltip } from "$lib/utils/overflow-tooltip";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { scrollOverflowAction } from "$lib/utils/scroll-overflow";
  import { SUBMENU_CLOSE_DELAY_MS, SUBMENU_OPEN_DELAY_MS } from "$lib/utils/menu-aim";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import ExplorerRowStar from "$lib/components/ui/ExplorerRowStar.svelte";
  import ChatNewDirectPicker from "./ChatNewDirectPicker.svelte";
  import ChatPrivateConversationsSection from "./ChatPrivateConversationsSection.svelte";
  import type { PrivateChannelRowArgs, PrivateRowAction, PrivateRowArgs } from "./ChatPrivateConversationsSection.svelte";
  import { getPrivateConversations, privateConversationsView } from "$lib/stores/private-conversations.svelte";
  import MoveStepMenuItems from "$lib/components/ui/MoveStepMenuItems.svelte";
  import ActionSheet from "$lib/components/ui/ActionSheet.svelte";
  import { TOUCH_MENUS } from "$lib/components/ui/picker-presentation";
  import { placedNextTo, starredSiblingGroups, steppedBy, type SidebarDropPlacement } from "$lib/utils/sidebar-order";
  import { createSidebarOrderDrag } from "$lib/utils/sidebar-order-drag.svelte";
  import { suppressClickAfterRelease } from "$lib/utils/click-suppression";
  import { TouchHoldArbiter, touchMovedBeyondSlop } from "$lib/utils/touch-hold";

  /** Which header opened the section menu: the default Channels group, Direct messages, or a custom section. */
  type SectionMenuTarget =
    | { kind: "channels" }
    | { kind: "direct" }
    | { kind: "section"; section: ChatSidebarSection };
  type ChatChannelSetupDialogComponent = typeof import("./ChatChannelSetupDialog.svelte").default;
  /** A pending custom order drop: the dragged channel lands before or after `targetId`. */
  interface RailReorder {
    targetId: string;
    placement: SidebarDropPlacement;
    orderedIds: string[];
  }
  /**
   * One touch on a channel row: `pending` until the hold activates, `held` while the finger rests on the lifted row,
   * and `dragging` once it moves past the slop. A release while `held` opens the row actions instead of dropping.
   */
  interface ChannelTouchPress {
    pointerId: number;
    channelId: string;
    startX: number;
    startY: number;
    phase: "pending" | "held" | "dragging";
  }

  let {
    presentation = "column",
    expanded,
    showCollapsedStrip,
    onExpand,
    onCollapse,
  }: {
    presentation?: "column" | "sheet" | "panel";
    expanded: boolean;
    showCollapsedStrip: boolean;
    onExpand: () => void;
    onCollapse: () => void;
  } = $props();

  /** The phone shell keeps the rail as a side drawer under the view, which closes after a channel opens. */
  const panel = $derived(presentation === "panel");
  const chat = useChat();
  const paneEvents = useChatPaneEvents();
  const chatSidebarOrder = getChatSidebarOrder();
  const preferences = getPreferences();
  const projects = useProjects();
  const tabs = getWorkspaceTabs();
  /** The phone panel leaves out new tabs; the docked rail opens channels in them. */
  const canOpenChannelTabs = $derived(tabs.canOpenTabs && !panel);
  const { t } = getLocalization();
  let query = $state("");
  let railElement = $state<HTMLElement | null>(null);
  let expandButton = $state<HTMLButtonElement>();
  let collapseButton = $state<HTMLButtonElement>();
  let channelMenuTrigger: HTMLElement | null = null;
  const menuViewportGap = 8;
  let sectionInput = $state<HTMLInputElement>();
  let sectionButton = $state<HTMLButtonElement>();
  let renameSectionInput = $state<HTMLInputElement>();
  let renamingSectionId = $state<string | null>(null);
  let sectionNameDraft = $state("");
  let sectionRenameControlPointerActive = false;
  let sectionMenuTrigger: HTMLButtonElement | null = null;
  let sectionContextMenuElement = $state<HTMLElement | null>(null);
  let sectionContextMenu = $state<{ target: SectionMenuTarget; x: number; y: number } | null>(null);
  let channelContextMenuElement = $state<HTMLElement | null>(null);
  let channelContextMenu = $state<{ channel: ChatChannelRead; x: number; y: number } | null>(null);
  let moveMenuTrigger = $state<HTMLButtonElement | null>(null);
  let moveMenuElement = $state<HTMLElement | null>(null);
  let moveMenuOpen = $state(false);
  let moveMenuPosition = $state<{ x: number; y: number } | null>(null);
  let moveMenuHoverTimer: ReturnType<typeof setTimeout> | null = null;
  let setupChannel = $state<ChatChannelRead | null | undefined>(undefined);
  let setupSectionId = $state<string | null>(null);
  /** Who the last private channel created here left out, named next to its row among the channels. */
  let privateSetupReport = $state.raw<PrivateSetupReport | null>(null);
  const privateConversations = getPrivateConversations();
  let directCollapsed = $state(false);
  /** The trigger the picker of people to start a direct conversation with is anchored to while it is open. */
  let directPickerAnchor = $state<HTMLElement | null>(null);
  let directAddButton = $state<HTMLButtonElement | null>(null);
  /** Who the direct conversation this device last set up left out, named next to its row. */
  let directSetupReport = $state.raw<PrivateSetupReport | null>(null);
  const directUnavailableId = `direct-unavailable-${crypto.randomUUID()}`;
  /** The actions menu of a direct conversation or pending start row, with the actions it offered when opened. */
  let privateRowMenu = $state.raw<{ key: string; title: string; actions: PrivateRowAction[]; x: number; y: number } | null>(null);
  let privateRowMenuElement = $state<HTMLElement | null>(null);
  let privateRowMenuTrigger: HTMLButtonElement | null = null;
  const directView = $derived(projects.selectedProjectId
    ? privateConversationsView(privateConversations.read(projects.selectedProjectId))
    : null);
  /** Whether this device can start a direct conversation in the selected project. */
  const canStartDirect = $derived(directView !== null && canStartPrivateConversation(directView));
  /** Whether the selected project is not shared, which the start button's tooltip says in place of its action. */
  const directNotShared = $derived(directView !== null && !directView.projectShared);
  let SetupDialog = $state<ChatChannelSetupDialogComponent | null>(null);
  let setupDialogLoad: Promise<void> | null = null;
  let sections = $state<ChatSidebarSection[]>([]);
  let loadedProjectId = $state<string | null>(null);
  let newSectionName = $state("");
  let creatingSection = $state(false);
  let channelsCollapsed = $state(false);
  let archiveCandidate = $state<ChatChannelRead | null>(null);
  let deleteSectionCandidate = $state<ChatSidebarSection | null>(null);
  let railError = $state<string | null>(null);
  /** Message search for the current query; a failure replaces the results and belongs to the query that failed. */
  type MessageSearch =
    | { status: "idle" }
    | { status: "loading"; results: ChatMessageSearchResultRead[] }
    | { status: "ready"; results: ChatMessageSearchResultRead[] }
    | { status: "failed"; error: string };
  let messageSearch = $state.raw<MessageSearch>({ status: "idle" });
  let messageSearchRequest = 0;
  const messageSearchResults = $derived(messageSearch.status === "loading" || messageSearch.status === "ready" ? messageSearch.results : []);
  /** Channels the project reads; private and held channels are listed once, in their own section. */
  const matchingChannels = $derived(chat.activeChannels.filter((channel) => listsAmongProjectChannels(channel) && matchesQuery(channel)));
  const assignedChannelIds = $derived(new Set(sections.flatMap((section) => section.channelIds)));
  const unsectionedChannels = $derived(
    chatSidebarOrder.sortChannels(loadedProjectId, matchingChannels.filter((channel) => !assignedChannelIds.has(channel.id))),
  );
  const orderedSections = $derived(orderChatSidebarSections(sections, chatSidebarOrder.orderForProject(loadedProjectId)));
  /** Channels and sections reorder in the custom order of the open project, except in search results. */
  const customOrderActive = $derived(
    loadedProjectId !== null && chatSidebarOrder.orderForProject(loadedProjectId) === "custom" && !query.trim(),
  );
  /** Each channel maps to the channels it can trade places with: the same section and starred state. */
  const channelSiblings = $derived.by(() => starredSiblingGroups(
    [unsectionedChannels, ...orderedSections.map(sectionChannels)].map((list) => list.map((channel) => channel.id)),
    (channelId) => chatSidebarOrder.isChannelStarred(channelId),
  ));
  let draggedChannelId = $state<string | null>(null);
  let railReorder = $state.raw<RailReorder | null>(null);
  /** The section a touch-dragged channel would move into, with `null` for the default Channels group. */
  let touchDropSectionId = $state<string | null | undefined>(undefined);
  let channelTouchPress = $state.raw<ChannelTouchPress | null>(null);
  const channelTouchHold = new TouchHoldArbiter();
  /** Sections drag from their heading in the custom order, outside search and renaming, like Projects sidebar sections. */
  const sectionDrag = createSidebarOrderDrag({
    getIds: () => orderedSections.map((section) => section.id),
    enabled: () => customOrderActive && renamingSectionId === null,
    isStarred: (sectionId) => sections.some((section) => section.id === sectionId && section.starred === true),
    save: async (orderedIds) => persist(reorderChatSidebarSections(sections, orderedIds)),
    description: "chat sidebar sections",
    onHoldRelease: (sectionId) => {
      const section = sections.find((candidate) => candidate.id === sectionId);
      const sectionElement = [...railElement?.querySelectorAll<HTMLElement>("[data-chat-section-drop]") ?? []]
        .find((element) => element.dataset.chatSectionDrop === sectionId);
      const trigger = sectionElement?.querySelector<HTMLButtonElement>(":scope > .section-heading .explorer-row-action");
      if (section && trigger) void openSectionContextMenu(trigger, { kind: "section", section });
    },
  });
  $effect(() => sectionDrag.reset);
  $effect(() => endChannelTouchDrag);

  function searchAuthorDisplayName(result: ChatMessageSearchResultRead): string {
    if (result.authorParticipantId === null || result.authorKind === null) {
      return result.authorDisplayName || t("chat.timeline.unknownAuthor");
    }
    return chatParticipantDisplayName(
      {
        id: result.authorParticipantId,
        kind: result.authorKind,
        displayName: result.authorDisplayName,
      },
      preferences.profileDisplayName,
      t("chat.timeline.you"),
    );
  }

  $effect(() => {
    const projectId = projects.selectedProjectId;
    if (!projectId || projectId === loadedProjectId) return;
    const projectChannels = chat.activeChannels.filter((channel) => channel.projectId === projectId);
    if (projectChannels.length === 0 && chat.activeChannels.length > 0) return;
    loadedProjectId = projectId;
    renamingSectionId = null;
    sectionNameDraft = "";
    sections = normalizeChatSidebarSections(readChatSidebarSections(projectId), projectChannels.map((channel) => channel.id));
  });

  $effect(() => {
    const normalized = query.trim();
    if (normalized.length < 2) {
      messageSearchRequest += 1;
      messageSearch = { status: "idle" };
      return;
    }
    const request = ++messageSearchRequest;
    messageSearch = { status: "loading", results: untrack(() => messageSearchResults) };
    const timeout = window.setTimeout(() => {
      void chat.searchOrganizationalMessages(normalized)
        .then((results) => {
          if (request === messageSearchRequest) messageSearch = { status: "ready", results };
        })
        .catch((cause: unknown) => {
          if (request === messageSearchRequest) {
            messageSearch = { status: "failed", error: chatErrorMessage(cause, t("chatErrors.actions.channelAction")) };
          }
        });
    }, 180);
    return () => window.clearTimeout(timeout);
  });

  $effect(() => {
    const projectId = loadedProjectId;
    const channelIds = chat.activeChannels
      .filter((channel) => channel.projectId === projectId)
      .map((channel) => channel.id);
    if (!projectId) return;
    const normalized = normalizeChatSidebarSections(sections, channelIds);
    if (JSON.stringify(normalized) !== JSON.stringify(sections)) sections = normalized;
  });

  function matchesQuery(channel: ChatChannelRead): boolean {
    const normalized = query.trim().toLocaleLowerCase();
    return !normalized
      || channel.name.toLocaleLowerCase().includes(normalized)
      || channel.topic.toLocaleLowerCase().includes(normalized);
  }

  function sectionChannels(section: ChatSidebarSection): ChatChannelRead[] {
    const byId = new Map(matchingChannels.map((channel) => [channel.id, channel]));
    return chatSidebarOrder.sortChannels(loadedProjectId, section.channelIds.flatMap((id) => byId.get(id) ?? []));
  }

  function persist(next: ChatSidebarSection[]): void {
    sections = next;
    if (loadedProjectId) saveChatSidebarSections(loadedProjectId, next);
  }

  function toggleSection(sectionId: string): void {
    persist(sections.map((section) => section.id === sectionId
      ? { ...section, collapsed: !section.collapsed }
      : section));
  }

  function sectionToggleLabel(name: string, collapsed: boolean): string {
    return collapsed
      ? t("chat.channels.expandSection", name)
      : t("chat.channels.collapseSection", name);
  }

  /** Reveal the section draft and focus its name, or return to the section menu. */
  function toggleSectionDraft(): void {
    creatingSection = !creatingSection;
    newSectionName = "";
    if (creatingSection) void tick().then(() => sectionInput?.focus());
    else sectionButton?.focus();
  }

  function createSection(): void {
    const name = newSectionName.trim();
    if (!name || [...name].length > 80) return;
    persist([...sections, { id: `section:${crypto.randomUUID()}`, name, collapsed: false, channelIds: [] }]);
    newSectionName = "";
    creatingSection = false;
    sectionButton?.focus();
  }

  function deleteSection(section: ChatSidebarSection): void {
    persist(sections.filter((entry) => entry.id !== section.id));
    deleteSectionCandidate = null;
  }

  function confirmDeleteSection(): void {
    const section = deleteSectionCandidate;
    if (section) deleteSection(section);
  }

  function startSectionRename(section: ChatSidebarSection): void {
    renamingSectionId = section.id;
    sectionNameDraft = section.name;
    void tick().then(() => {
      if (renamingSectionId !== section.id) return;
      renameSectionInput?.focus();
      renameSectionInput?.select();
    });
  }

  function finishSectionRename(save: boolean): void {
    const sectionId = renamingSectionId;
    if (!sectionId) return;
    const name = sectionNameDraft.trim();
    renamingSectionId = null;
    sectionNameDraft = "";
    sectionRenameControlPointerActive = false;
    if (!save || !name || [...name].length > 80) return;
    const section = sections.find((entry) => entry.id === sectionId);
    if (!section || name === section.name) return;
    persist(sections.map((entry) => entry.id === sectionId ? { ...entry, name } : entry));
  }

  function handleSectionRenameKeydown(event: KeyboardEvent): void {
    if (event.key !== "Enter" && event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    finishSectionRenameAndFocus(event, event.key === "Enter");
  }

  function handleSectionRenameControlKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    finishSectionRenameAndFocus(event, false);
  }

  function finishSectionRenameAndFocus(event: Event, save: boolean): void {
    const target = event.currentTarget;
    const heading = target instanceof HTMLElement ? target.closest<HTMLElement>(".section-heading") : null;
    finishSectionRename(save);
    void tick().then(() => heading?.querySelector<HTMLButtonElement>(".section-toggle")?.focus());
  }

  function handleSectionRenameFocusOut(event: FocusEvent): void {
    const target = event.currentTarget;
    if (sectionRenameControlPointerActive || (target instanceof HTMLElement && event.relatedTarget instanceof Node && target.contains(event.relatedTarget))) return;
    finishSectionRename(true);
  }

  function releaseSectionRenameControlPointer(): void {
    window.setTimeout(() => { sectionRenameControlPointerActive = false; }, 0);
  }

  /** Title of a section actions sheet: the section name, or the built-in heading it belongs to. */
  function sectionMenuTitle(target: SectionMenuTarget): string {
    if (target.kind === "channels") return t("chat.channels.defaultSection");
    if (target.kind === "direct") return t("collaboration.privateChat.section");
    return target.section.name;
  }

  function closeSectionContextMenu(): void {
    sectionContextMenu = null;
  }

  async function toggleSectionContextMenu(event: MouseEvent, menuTarget: SectionMenuTarget): Promise<void> {
    const trigger = event.currentTarget;
    if (!(trigger instanceof HTMLButtonElement)) return;
    if (sectionContextMenu && sectionMenuTrigger === trigger) {
      closeSectionContextMenu();
      return;
    }
    await openSectionContextMenu(trigger, menuTarget);
  }

  /** Opens a section's actions from a right click or a long press on its heading. */
  function openSectionMenuFromHeading(event: MouseEvent, menuTarget: SectionMenuTarget): void {
    const trigger = event.currentTarget instanceof HTMLElement
      ? event.currentTarget.parentElement?.querySelector<HTMLButtonElement>(".explorer-row-action")
      : null;
    if (!trigger) return;
    event.preventDefault();
    void openSectionContextMenu(trigger, menuTarget);
  }

  /** Opens the actions of a section heading below its actions button. */
  async function openSectionContextMenu(trigger: HTMLButtonElement, menuTarget: SectionMenuTarget): Promise<void> {
    closeChannelContextMenu();
    closePrivateRowMenu();
    sectionMenuTrigger = trigger;
    const bounds = trigger.getBoundingClientRect();
    const initialX = bounds.left;
    const initialY = bounds.bottom;
    sectionContextMenu = { target: menuTarget, x: initialX, y: initialY };
    await tick();
    if (!sectionContextMenu || !sectionContextMenuElement || sectionMenuTrigger !== trigger) return;
    const menuBounds = sectionContextMenuElement.getBoundingClientRect();
    sectionContextMenu = {
      target: menuTarget,
      x: Math.min(Math.max(menuViewportGap, initialX), Math.max(menuViewportGap, window.innerWidth - menuBounds.width - menuViewportGap)),
      y: Math.min(Math.max(menuViewportGap, initialY), Math.max(menuViewportGap, window.innerHeight - menuBounds.height - menuViewportGap)),
    };
    (sectionContextMenuElement.querySelector<HTMLButtonElement>("button:not(:disabled)") ?? sectionContextMenuElement).focus();
  }

  function contextMenuSection(): ChatSidebarSection | null {
    return sectionContextMenu?.target.kind === "section" ? sectionContextMenu.target.section : null;
  }

  function createSectionFromContextMenu(): void {
    closeSectionContextMenu();
    toggleSectionDraft();
  }

  function renameSectionFromContextMenu(): void {
    const section = contextMenuSection();
    closeSectionContextMenu();
    if (section) startSectionRename(section);
  }

  function toggleSectionStarFromContextMenu(): void {
    const section = contextMenuSection();
    closeSectionContextMenu();
    if (section) persist(withChatSidebarSectionStarred(sections, section.id, section.starred !== true));
  }

  function deleteSectionFromContextMenu(): void {
    const section = contextMenuSection();
    closeSectionContextMenu();
    if (section) deleteSectionCandidate = section;
  }

  function moveChannel(channelId: string, sectionId: string | null): void {
    persist(moveChatChannelToSection(sections, channelId, sectionId));
  }

  /** Drop on a section moves the dragged channel into it. */
  function handleDrop(event: DragEvent, sectionId: string | null): void {
    event.preventDefault();
    clearRailDrag();
    const channelId = event.dataTransfer?.getData("application/x-ganbaru-chat-channel") ?? "";
    if (channelId) moveChannel(channelId, sectionId);
  }

  function beginDrag(event: DragEvent, channelId: string): void {
    // A touch drag runs on pointer events; a native drag from the same hold would compete with it.
    if (channelTouchPress) {
      event.preventDefault();
      return;
    }
    event.dataTransfer?.setData("application/x-ganbaru-chat-channel", channelId);
    if (event.dataTransfer) event.dataTransfer.effectAllowed = "move";
    draggedChannelId = channelId;
  }

  function clearRailDrag(): void {
    draggedChannelId = null;
    railReorder = null;
    touchDropSectionId = undefined;
  }

  /** Before or after the hovered element, split at its vertical middle. */
  function dropPlacement(event: DragEvent): SidebarDropPlacement {
    const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return event.clientY < bounds.top + bounds.height / 2 ? "before" : "after";
  }

  function setRailReorder(next: RailReorder | null): void {
    const current = railReorder;
    if (current?.targetId === next?.targetId && current?.placement === next?.placement) return;
    railReorder = next;
  }

  /**
   * A channel dragged over a sibling in the custom order claims the drop as a reorder; over any other row the drop
   * falls through to the section, which moves the channel there.
   */
  function handleChannelDragOver(event: DragEvent, channelId: string): void {
    const sourceId = draggedChannelId;
    if (!sourceId) return;
    const placement = dropPlacement(event);
    const orderedIds = customOrderActive
      ? placedNextTo(channelSiblings.get(sourceId) ?? [], sourceId, channelId, placement)
      : null;
    if (!orderedIds) {
      setRailReorder(null);
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    setRailReorder({ targetId: channelId, placement, orderedIds });
  }

  function handleChannelDrop(event: DragEvent, channelId: string): void {
    const reorder = railReorder;
    if (!reorder || reorder.targetId !== channelId || !loadedProjectId) return;
    event.preventDefault();
    event.stopPropagation();
    clearRailDrag();
    chatSidebarOrder.setCustomSiblingOrder(loadedProjectId, reorder.orderedIds);
  }

  /** A channel dragged over a section, outside its rows, drops into the section and clears a stale reorder line. */
  function handleSectionDragOver(event: DragEvent): void {
    event.preventDefault();
    setRailReorder(null);
  }

  /**
   * A touch on a channel row lifts the channel after a stationary hold, while a swipe keeps scrolling the rail. Moving
   * the lifted channel follows the same drops as a mouse drag, a reorder among its siblings or a move into a section,
   * and releasing it without moving opens its actions.
   */
  function handleChannelPointerDown(event: PointerEvent, channelId: string): void {
    if (event.pointerType !== "touch" || event.button !== 0 || !event.isPrimary || channelTouchPress) return;
    if (event.target instanceof Element && event.target.closest(".explorer-row-action")) return;
    const press: ChannelTouchPress = { pointerId: event.pointerId, channelId, startX: event.clientX, startY: event.clientY, phase: "pending" };
    channelTouchPress = press;
    window.addEventListener("pointermove", handleChannelTouchMove);
    window.addEventListener("pointerup", handleChannelTouchUp);
    window.addEventListener("pointercancel", endChannelTouchDrag);
    channelTouchHold.begin(event, () => {
      if (channelTouchPress !== press) return;
      channelTouchPress = { ...press, phase: "held" };
      draggedChannelId = channelId;
    });
  }

  function handleChannelTouchMove(event: PointerEvent): void {
    const press = channelTouchPress;
    if (event.pointerId !== press?.pointerId || !draggedChannelId || press.phase === "pending") return;
    if (press.phase === "held") {
      if (!touchMovedBeyondSlop(event.clientX - press.startX, event.clientY - press.startY)) return;
      channelTouchPress = { ...press, phase: "dragging" };
    }
    updateChannelTouchTarget(event.clientX, event.clientY);
  }

  /** Resolve the row or section under the finger into a reorder line or a section drop. */
  function updateChannelTouchTarget(clientX: number, clientY: number): void {
    const sourceId = draggedChannelId;
    if (!sourceId) return;
    const hit = document.elementFromPoint(clientX, clientY);
    const row = hit?.closest<HTMLElement>("[data-chat-channel-id]");
    const targetId = row?.dataset.chatChannelId;
    if (row && targetId && customOrderActive) {
      const bounds = row.getBoundingClientRect();
      const placement: SidebarDropPlacement = clientY < bounds.top + bounds.height / 2 ? "before" : "after";
      const orderedIds = placedNextTo(channelSiblings.get(sourceId) ?? [], sourceId, targetId, placement);
      if (orderedIds) {
        touchDropSectionId = undefined;
        setRailReorder({ targetId, placement, orderedIds });
        return;
      }
    }
    setRailReorder(null);
    const section = hit?.closest<HTMLElement>("[data-chat-section-drop]");
    touchDropSectionId = section ? section.dataset.chatSectionDrop || null : undefined;
  }

  function handleChannelTouchUp(event: PointerEvent): void {
    const press = channelTouchPress;
    if (event.pointerId !== press?.pointerId) return;
    const channelId = draggedChannelId;
    const reorder = railReorder;
    const sectionId = touchDropSectionId;
    endChannelTouchDrag();
    if (!channelId) return;
    suppressClickAfterRelease();
    if (press.phase === "held") {
      const channel = chat.activeChannels.find((candidate) => candidate.id === channelId);
      if (channel) void openChannelContextMenu(event, channel);
      return;
    }
    if (reorder && loadedProjectId) {
      chatSidebarOrder.setCustomSiblingOrder(loadedProjectId, reorder.orderedIds);
      return;
    }
    if (sectionId === undefined) return;
    const currentSectionId = sections.find((section) => section.channelIds.includes(channelId))?.id ?? null;
    if (sectionId !== currentSectionId) moveChannel(channelId, sectionId);
  }

  function endChannelTouchDrag(): void {
    window.removeEventListener("pointermove", handleChannelTouchMove);
    window.removeEventListener("pointerup", handleChannelTouchUp);
    window.removeEventListener("pointercancel", endChannelTouchDrag);
    channelTouchHold.finish();
    channelTouchPress = null;
    clearRailDrag();
  }

  function reorderLine(id: string, placement: SidebarDropPlacement): boolean {
    return railReorder?.targetId === id && railReorder.placement === placement;
  }

  function moveChannelStep(channelId: string, step: -1 | 1): void {
    const orderedIds = steppedBy(channelSiblings.get(channelId) ?? [], channelId, step);
    if (orderedIds && loadedProjectId) chatSidebarOrder.setCustomSiblingOrder(loadedProjectId, orderedIds);
  }

  async function openChannelContextMenu(event: MouseEvent, channel: ChatChannelRead): Promise<void> {
    event.preventDefault();
    const trigger = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    if (event.type === "click" && trigger?.classList.contains("explorer-row-action") && channelContextMenu?.channel.id === channel.id) {
      closeChannelContextMenu();
      return;
    }
    closeSectionContextMenu();
    closePrivateRowMenu();
    hideMoveMenu();
    channelMenuTrigger = trigger;
    const triggerBounds = trigger?.getBoundingClientRect();
    const openedFromKeyboard = event.type === "click" || (event.clientX === 0 && event.clientY === 0);
    const initialX = openedFromKeyboard ? triggerBounds?.left ?? menuViewportGap : event.clientX;
    const initialY = openedFromKeyboard ? triggerBounds?.bottom ?? menuViewportGap : event.clientY;
    channelContextMenu = { channel, x: initialX, y: initialY };
    await tick();
    if (!channelContextMenuElement || channelContextMenu?.channel.id !== channel.id) return;
    const menuBounds = channelContextMenuElement.getBoundingClientRect();
    channelContextMenu = {
      channel,
      x: Math.min(Math.max(menuViewportGap, initialX), Math.max(menuViewportGap, window.innerWidth - menuBounds.width - menuViewportGap)),
      y: Math.min(Math.max(menuViewportGap, initialY), Math.max(menuViewportGap, window.innerHeight - menuBounds.height - menuViewportGap)),
    };
    channelContextMenuElement.querySelector<HTMLButtonElement>("button")?.focus();
  }

  function clearMoveMenuHoverTimer(): void {
    if (moveMenuHoverTimer !== null) clearTimeout(moveMenuHoverTimer);
    moveMenuHoverTimer = null;
  }

  /** Open or close the move submenu after the shared hover delay, so a passing pointer does not toggle it. */
  function scheduleMoveMenu(open: boolean): void {
    clearMoveMenuHoverTimer();
    if (moveMenuOpen === open) return;
    moveMenuHoverTimer = setTimeout(() => {
      moveMenuHoverTimer = null;
      if (open) void showMoveMenu();
      else hideMoveMenu();
    }, open ? SUBMENU_OPEN_DELAY_MS : SUBMENU_CLOSE_DELAY_MS);
  }

  function hideMoveMenu(): void {
    clearMoveMenuHoverTimer();
    moveMenuOpen = false;
    moveMenuPosition = null;
  }

  function closeChannelContextMenu(): void {
    channelContextMenu = null;
    hideMoveMenu();
  }

  async function showMoveMenu(focusFirst = false): Promise<void> {
    clearMoveMenuHoverTimer();
    if (!channelContextMenu) return;
    moveMenuOpen = true;
    await tick();
    const triggerBounds = moveMenuTrigger?.getBoundingClientRect();
    const menuBounds = channelContextMenuElement?.getBoundingClientRect();
    const submenuBounds = moveMenuElement?.getBoundingClientRect();
    if (!triggerBounds || !menuBounds || !submenuBounds || !moveMenuOpen) return;

    const spaceRight = window.innerWidth - menuBounds.right - menuViewportGap;
    const spaceLeft = menuBounds.left - menuViewportGap;
    const preferredX = spaceRight >= submenuBounds.width || spaceRight >= spaceLeft
      ? menuBounds.right - 1
      : menuBounds.left - submenuBounds.width + 1;
    moveMenuPosition = {
      x: Math.min(Math.max(menuViewportGap, preferredX), Math.max(menuViewportGap, window.innerWidth - submenuBounds.width - menuViewportGap)),
      y: Math.min(Math.max(menuViewportGap, triggerBounds.top), Math.max(menuViewportGap, window.innerHeight - submenuBounds.height - menuViewportGap)),
    };
    if (focusFirst) {
      await tick();
      moveMenuElement?.querySelector<HTMLButtonElement>("button")?.focus();
    }
  }

  function editChannelFromContextMenu(): void {
    const menu = channelContextMenu;
    if (!menu) return;
    closeChannelContextMenu();
    openEdit(menu.channel);
  }

  /** Opens the channel with its notes, which the header shows. */
  async function openNotesFromContextMenu(): Promise<void> {
    const menu = channelContextMenu;
    if (!menu) return;
    closeChannelContextMenu();
    await selectChannel(menu.channel.id);
    paneEvents.dispatchEvent(new CustomEvent(CHAT_OPEN_CHANNEL_NOTES_EVENT, {
      detail: { channelId: menu.channel.id } satisfies ChatOpenChannelNotesDetail,
    }));
  }

  function moveChannelFromContextMenu(sectionId: string | null): void {
    const menu = channelContextMenu;
    if (!menu) return;
    closeChannelContextMenu();
    moveChannel(menu.channel.id, sectionId);
  }

  function toggleChannelStarFromContextMenu(): void {
    const menu = channelContextMenu;
    if (!menu) return;
    closeChannelContextMenu();
    chatSidebarOrder.setChannelStarred(menu.channel.id, !chatSidebarOrder.isChannelStarred(menu.channel.id));
  }

  function archiveChannelFromContextMenu(): void {
    const menu = channelContextMenu;
    if (!menu) return;
    closeChannelContextMenu();
    archiveCandidate = menu.channel;
  }

  async function confirmArchive(): Promise<void> {
    const channel = archiveCandidate;
    archiveCandidate = null;
    if (!channel) return;
    railError = null;
    try {
      await chat.archiveChannel(channel);
    } catch (cause: unknown) {
      railError = chatErrorMessage(cause, t("chatErrors.actions.channelAction"));
    }
  }

  function savedChannel(channel: ChatChannelRead, sectionId: string | null, setup: PrivateSetupReport | null): void {
    if (setup) privateSetupReport = setup;
    else moveChannel(channel.id, sectionId);
    setupChannel = undefined;
    setupSectionId = null;
    if (panel) onCollapse();
  }

  /** Collapse the docked rail and keep focus on the control that reopens it. */
  function collapseToStrip(): void {
    onCollapse();
    if (showCollapsedStrip) void tick().then(() => expandButton?.focus());
  }

  /** Expand the docked rail and keep focus on the control that collapses it. */
  function expandFromStrip(): void {
    onExpand();
    void tick().then(() => collapseButton?.focus());
  }

  /** Focus the persistent search field after the rail has opened. */
  function openSearch(): void {
    void tick().then(() => railElement?.querySelector<HTMLInputElement>('input[type="search"]')?.focus());
  }

  /** Load the channel setup dialog only when a channel is created or edited. */
  function loadSetupDialog(): Promise<void> {
    if (SetupDialog) return Promise.resolve();
    setupDialogLoad ??= import("./ChatChannelSetupDialog.svelte")
      .then((module) => { SetupDialog = module.default; })
      .catch((cause: unknown) => {
        railError = chatErrorMessage(cause, t("chatErrors.actions.channelAction"));
        setupChannel = undefined;
        setupSectionId = null;
      })
      .finally(() => { setupDialogLoad = null; });
    return setupDialogLoad;
  }

  function openCreate(sectionId: string | null = null): void {
    onExpand();
    setupChannel = null;
    setupSectionId = sectionId;
    void loadSetupDialog();
  }

  function openEdit(channel: ChatChannelRead): void {
    setupChannel = channel;
    setupSectionId = sections.find((section) => section.channelIds.includes(channel.id))?.id ?? null;
    void loadSetupDialog();
  }

  function editChannelFromEvent(event: Event): void {
    const channelId = event instanceof CustomEvent
      && typeof event.detail === "object"
      && event.detail !== null
      && "channelId" in event.detail
      && typeof event.detail.channelId === "string"
      ? event.detail.channelId
      : null;
    const channel = chat.activeChannels.find((entry) => entry.id === channelId);
    if (channel) openEdit(channel);
  }

  async function selectChannel(channelId: string): Promise<void> {
    railError = null;
    try {
      await chat.selectChannel(channelId);
      if (panel) onCollapse();
    } catch (cause: unknown) {
      railError = chatErrorMessage(cause, t("chatErrors.actions.channelAction"));
    }
  }

  /** Shows a direct conversation in the timeline, closing the rail where it covers the timeline. */
  function openDirect(target: ChatDirectConversationTarget): void {
    railError = null;
    chat.openDirectConversation(target);
    if (panel) onCollapse();
  }

  /** Moves the timeline off a discarded private conversation, whether a channel or direct. */
  function leaveDiscarded(conversationId: string, channelId: string | null): void {
    if (channelId !== null) void chat.leaveDiscardedChannel(channelId);
    else void chat.leaveDirectConversation(conversationId);
  }

  /** Opens the picker of people to start a direct conversation with, anchored to the trigger that asked for it. */
  function openNewDirect(anchor: HTMLElement | null): void {
    closeSectionContextMenu();
    directCollapsed = false;
    directPickerAnchor = anchor ?? directAddButton;
  }

  /** Opens the direct conversation a pick reached and keeps who its setup left out for its row. */
  function openPickedDirect(target: ChatDirectConversationTarget, report: PrivateSetupReport | null): void {
    directPickerAnchor = null;
    if (report) directSetupReport = report;
    openDirect(target);
  }

  function closePrivateRowMenu(): void {
    privateRowMenu = null;
  }

  /** Opens or closes the actions menu of a direct conversation or pending start row, next to its trigger or pointer. */
  async function openPrivateRowMenu(event: MouseEvent, key: string, title: string, actions: PrivateRowAction[]): Promise<void> {
    event.preventDefault();
    const trigger = event.currentTarget instanceof HTMLButtonElement && event.currentTarget.classList.contains("explorer-row-action")
      ? event.currentTarget
      : null;
    if (trigger && privateRowMenu?.key === key) {
      closePrivateRowMenu();
      return;
    }
    if (actions.length === 0) return;
    closeSectionContextMenu();
    closeChannelContextMenu();
    privateRowMenuTrigger = trigger;
    const bounds = trigger?.getBoundingClientRect();
    const initialX = bounds ? bounds.left : event.clientX;
    const initialY = bounds ? bounds.bottom : event.clientY;
    privateRowMenu = { key, title, actions, x: initialX, y: initialY };
    await tick();
    if (privateRowMenu?.key !== key || !privateRowMenuElement) return;
    const menuBounds = privateRowMenuElement.getBoundingClientRect();
    privateRowMenu = {
      key,
      title,
      actions,
      x: Math.min(Math.max(menuViewportGap, initialX), Math.max(menuViewportGap, window.innerWidth - menuBounds.width - menuViewportGap)),
      y: Math.min(Math.max(menuViewportGap, initialY), Math.max(menuViewportGap, window.innerHeight - menuBounds.height - menuViewportGap)),
    };
    (privateRowMenuElement.querySelector<HTMLButtonElement>("button:not(:disabled)") ?? privateRowMenuElement).focus();
  }

  function runPrivateRowAction(action: PrivateRowAction): void {
    closePrivateRowMenu();
    action.run();
  }

  function openChannelInNewTab(channel: ChatChannelRead, intent: OpenInNewTabIntent): void {
    openPlaceInTab("chat", channel.projectId, { type: "chat-channel", id: channel.id }, intent);
  }

  /** Route a row click to a new tab when the gesture asks for one, else open the channel here. */
  function handleChannelRowClick(event: MouseEvent, channel: ChatChannelRead): void {
    const intent = canOpenChannelTabs ? openInNewTabIntent(event) : null;
    if (intent) {
      event.preventDefault();
      openChannelInNewTab(channel, intent);
      return;
    }
    if (event.type === "click") void selectChannel(channel.id);
  }

  function openChannelInNewTabFromContextMenu(): void {
    const channel = channelContextMenu?.channel;
    closeChannelContextMenu();
    if (channel) openChannelInNewTab(channel, { background: false });
  }

  async function openMessageResult(result: ChatMessageSearchResultRead): Promise<void> {
    railError = null;
    try {
      await chat.openMessageSearchResult(result);
      query = "";
      if (panel) onCollapse();
    } catch (cause: unknown) {
      railError = chatErrorMessage(cause, t("chatErrors.actions.channelAction"));
    }
  }

  function searchExcerpt(result: ChatMessageSearchResultRead): string {
    return result.excerpt.replace(/<\/?mark>/g, "");
  }

  function projectName(projectId: string): string {
    return projects.projects.find((project) => project.id === projectId)?.name ?? t("chat.title");
  }

  onMount(() => {
    const createChannel = () => openCreate();
    const focusSearch = () => {
      onExpand();
      openSearch();
    };
    const closeOpenMenus = (event: PointerEvent) => {
      // Sheets portal outside the rail; their backdrop, Back, and Escape own dismissal.
      if (TOUCH_MENUS) return;
      const target = event.target;
      if (!(target instanceof Node)) return;
      if (sectionContextMenu && !sectionContextMenuElement?.contains(target)
        && !sectionMenuTrigger?.contains(target)) closeSectionContextMenu();
      if (channelContextMenu && !channelContextMenuElement?.contains(target)
        && !(channelMenuTrigger?.classList.contains("explorer-row-action") && channelMenuTrigger.contains(target))) {
        closeChannelContextMenu();
      }
      if (privateRowMenu && !privateRowMenuElement?.contains(target) && !privateRowMenuTrigger?.contains(target)) {
        closePrivateRowMenu();
      }
    };
    paneEvents.addEventListener("ganbaru:chat-new-channel", createChannel);
    paneEvents.addEventListener("ganbaru:chat-edit-channel", editChannelFromEvent);
    paneEvents.addEventListener("ganbaru:chat-focus-search", focusSearch);
    document.addEventListener("pointerdown", closeOpenMenus);
    const unsubscribeVault = onActiveVaultIdentityChange(() => {
      loadedProjectId = null;
      sections = [];
      renamingSectionId = null;
      sectionNameDraft = "";
    });
    return () => {
      paneEvents.removeEventListener("ganbaru:chat-new-channel", createChannel);
      paneEvents.removeEventListener("ganbaru:chat-edit-channel", editChannelFromEvent);
      paneEvents.removeEventListener("ganbaru:chat-focus-search", focusSearch);
      document.removeEventListener("pointerdown", closeOpenMenus);
      unsubscribeVault();
      clearMoveMenuHoverTimer();
    };
  });
</script>

{#if panel}
  <MobileSidebarPanel
    open={expanded}
    title={t("chat.channels.explorerLabel")}
    searchLabel={t("chat.channels.search")}
    clearSearchLabel={t("chat.channels.clearSearch")}
    bind:query
    onOpen={onExpand}
    onClose={onCollapse}
  >
    <div bind:this={railElement} class="explorer-sidebar explorer-touch explorer-panel explorer-panel-rows-first flex min-h-0 flex-1 flex-col" role="group" aria-label={t("chat.channels.explorerLabel")}>
      {@render railBody("hide-scrollbar min-h-0 flex-1 overflow-y-auto overscroll-contain px-2 pb-2")}
    </div>
    {#if expanded}
      {@render railMenus()}
      {@render railDialogs()}
    {/if}
  </MobileSidebarPanel>
  {#if !expanded}
    {@render railMenus()}
    {@render railDialogs()}
  {/if}
{:else}
  {#if expanded || showCollapsedStrip}
    <aside bind:this={railElement} class="explorer-sidebar flex h-full min-h-0 flex-col" class:explorer-dock={showCollapsedStrip} class:explorer-dock-collapsed={showCollapsedStrip && !expanded} aria-label={t("chat.channels.explorerLabel")}>
      {#if showCollapsedStrip}
        <div class="explorer-dock-rail" aria-hidden={expanded} inert={expanded}>
          <div class="explorer-toolbar justify-center"><button bind:this={expandButton} type="button" class="explorer-icon" aria-expanded="false" data-app-tooltip={t("common.withShortcut", t("chat.openRail"), formatShortcut(SIDEBAR_TOGGLE_SHORTCUT))} aria-label={t("chat.openRail")} onclick={expandFromStrip}><ChevronsRight size={16} /></button></div>
        </div>
      {/if}
      <div class="flex h-full min-h-0 flex-col" class:explorer-dock-content={showCollapsedStrip} inert={!expanded}>
        <div class="explorer-toolbar">
          <SearchField bind:value={query} label={t("chat.channels.search")} clearLabel={t("chat.channels.clearSearch")} inline focusOnMount={false} />
          <button bind:this={collapseButton} type="button" class="explorer-icon" data-chat-rail-close aria-label={t("chat.collapseRail")} aria-expanded="true" data-app-tooltip={t("common.withShortcut", t("chat.collapseRail"), formatShortcut(SIDEBAR_TOGGLE_SHORTCUT))} onclick={collapseToStrip}><ChevronsLeft size={16} /></button>
        </div>
        {@render railBody("explorer-list min-h-0 flex-1 pb-2")}
      </div>
    </aside>
  {/if}
  {@render railMenus()}
  {@render railDialogs()}
{/if}

{#snippet railBody(listClass: string)}
      {#if creatingSection}
        <form class="mx-2 mb-2 flex gap-1" onsubmit={(event) => { event.preventDefault(); createSection(); }}>
          <input bind:this={sectionInput} class="field min-w-0 flex-1 text-xs" bind:value={newSectionName} maxlength="80" placeholder={t("chat.channels.sectionName")} aria-label={t("chat.channels.sectionName")} onkeydown={(event) => { if (event.key === "Escape") { event.stopPropagation(); toggleSectionDraft(); } }} />
          <button type="submit" class="explorer-icon" disabled={!newSectionName.trim()} aria-label={t("chat.channels.add")}><Plus size={16} /></button>
        </form>
      {/if}

      {#if railError}<Notice class="mx-2 mb-1 px-2 py-1 text-xs" message={railError} />{/if}

      <div use:scrollOverflowAction class={listClass}>
        {#if query.trim().length >= 2}
          <section class="message-results" aria-label={t("chat.organization.messageSearchResults")}>
            <div class="section-heading"><span>{t("chat.organization.messages")}</span>{#if messageSearch.status === "loading"}<LoaderCircle size={12} class="animate-spin" aria-label={t("common.loading")} />{/if}</div>
            {#each messageSearchResults as result (result.messageItemId)}
              <button type="button" class="message-result" onclick={() => void openMessageResult(result)}>
                <span><strong>{searchAuthorDisplayName(result)}</strong><small>{projectName(result.projectId)} · #{result.channelName}{#if result.replyThreadId} · {t("chat.organization.thread")}{/if}</small></span>
                <span>{searchExcerpt(result)}</span>
              </button>
            {/each}
            {#if messageSearch.status === "failed"}<Notice class="mx-2 mb-1 px-2 py-1 text-xs" message={messageSearch.error} />
            {:else if messageSearch.status === "ready" && messageSearchResults.length === 0}<p class="px-2 py-1 text-xs text-muted-foreground">{t("chat.organization.noMessageSearchResults")}</p>{/if}
          </section>
        {/if}
        <section class="channel-section" role="group" data-chat-section-drop="" class:rail-drop-section={touchDropSectionId === null} ondragover={handleSectionDragOver} ondrop={(event) => handleDrop(event, null)}>
          <div class="section-heading">
            <button type="button" class="section-toggle" class:collapsed={channelsCollapsed} aria-label={sectionToggleLabel(t("chat.channels.defaultSection"), channelsCollapsed)} aria-expanded={!channelsCollapsed} onclick={() => { channelsCollapsed = !channelsCollapsed; }} oncontextmenu={(event) => openSectionMenuFromHeading(event, { kind: "channels" })}>
              <span use:overflowTooltip={t("chat.channels.defaultSection")}>{t("chat.channels.defaultSection")}</span>
              {#if channelsCollapsed}<ChevronRight class="section-chevron" size={13} />{:else}<ChevronDown class="section-chevron" size={13} />{/if}
            </button>
            <button type="button" class="section-create-action" aria-label={t("chat.channels.createTitle")} data-app-tooltip={t("chat.channels.createTitle")} onclick={() => openCreate()}><Plus size={13} /></button>
            <button bind:this={sectionButton} type="button" class="explorer-icon explorer-row-action" aria-label={t("chat.moreActions")} data-app-tooltip-disabled="true" aria-haspopup="menu" aria-expanded={sectionContextMenu?.target.kind === "channels"} onclick={(event) => void toggleSectionContextMenu(event, { kind: "channels" })}><EllipsisVertical size={14} /></button>
          </div>
          {#if !channelsCollapsed}
            {#if chat.channelsLoading && projects.selectedProjectId}
              <div class="channel-row explorer-row-label channel-loading" role="status" aria-label={t("common.loading")}>
                <Hash size={COMPACT_IDENTITY_ICON_SIZE} strokeWidth={COMPACT_IDENTITY_ICON_STROKE_WIDTH} class="explorer-row-icon" />
                <span class="min-w-0 flex-1 truncate">general</span>
                <LoaderCircle size={12} class="animate-spin" />
              </div>
            {:else}
              {#each unsectionedChannels as channel (channel.id)}
                {@render ChannelRow({ channel })}
              {/each}
              {#if unsectionedChannels.length === 0 && query}<p class="px-2 py-1 text-xs text-muted-foreground">{t("chat.channels.noResults")}</p>{/if}
            {/if}
          {/if}
          {#if projects.selectedProjectId && !query.trim() && !channelsCollapsed}
            <ChatPrivateConversationsSection part="channels" projectId={projects.selectedProjectId} selectedChannelId={chat.channelArchiveOpen ? null : chat.selectedChannelId} setupReport={privateSetupReport} onSetupReportUsed={() => { privateSetupReport = null; }} channelRow={privateChannelRow} privateRow={PrivateRow} onOpenChannel={(channelId) => void selectChannel(channelId)} onOpenDirect={openDirect} onDiscarded={leaveDiscarded} />
          {/if}
        </section>

        {#each orderedSections as section (section.id)}
          <section
            class="channel-section"
            role="group"
            {@attach sectionDrag.item(section.id)}
            data-chat-section-drop={section.id}
            class:rail-drop-section={touchDropSectionId === section.id}
            ondragover={handleSectionDragOver}
            ondrop={(event) => handleDrop(event, section.id)}
          >
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              class="section-heading"
              class:section-renaming={renamingSectionId === section.id}
              onfocusout={(event) => { if (renamingSectionId === section.id) handleSectionRenameFocusOut(event); }}
            >
              {#if renamingSectionId === section.id}
                <input
                  bind:this={renameSectionInput}
                  class="section-rename-input"
                  bind:value={sectionNameDraft}
                  maxlength="80"
                  aria-label={t("chat.channels.sectionName")}
                  data-app-shortcuts="ignore"
                  onkeydown={handleSectionRenameKeydown}
                />
                <button type="button" class="explorer-icon section-rename-control" aria-label={t("chat.save")} disabled={!sectionNameDraft.trim() || [...sectionNameDraft.trim()].length > 80} data-app-tooltip-disabled="true" onpointerdown={() => { sectionRenameControlPointerActive = true; }} onpointerup={releaseSectionRenameControlPointer} onpointercancel={() => { sectionRenameControlPointerActive = false; }} onkeydown={handleSectionRenameControlKeydown} onclick={(event) => finishSectionRenameAndFocus(event, true)}><Check size={14} /></button>
                <button type="button" class="explorer-icon section-rename-control" aria-label={t("chat.cancel")} data-app-tooltip-disabled="true" onpointerdown={() => { sectionRenameControlPointerActive = true; }} onpointerup={releaseSectionRenameControlPointer} onpointercancel={() => { sectionRenameControlPointerActive = false; }} onkeydown={handleSectionRenameControlKeydown} onclick={(event) => finishSectionRenameAndFocus(event, false)}><X size={14} /></button>
              {:else}
                <button type="button" class="section-toggle" class:collapsed={section.collapsed} aria-label={sectionToggleLabel(section.name, section.collapsed)} aria-expanded={!section.collapsed} onpointerdown={(event) => sectionDrag.pointerDown(event, section.id)} onclick={() => toggleSection(section.id)} oncontextmenu={(event) => openSectionMenuFromHeading(event, { kind: "section", section })}>
                  {#if section.starred}<Star class="section-star size-2.5 shrink-0 translate-y-[-0.05em] fill-current text-primary" aria-hidden="true" />{/if}
                  <span use:overflowTooltip={section.name}>{section.name}</span>
                  {#if section.collapsed}<ChevronRight class="section-chevron" size={13} />{:else}<ChevronDown class="section-chevron" size={13} />{/if}
                </button>
                <button type="button" class="section-create-action" aria-label={t("chat.channels.createTitle")} data-app-tooltip={t("chat.channels.createTitle")} onclick={() => openCreate(section.id)}><Plus size={13} /></button>
                <button type="button" class="explorer-icon explorer-row-action" aria-label={`${t("chat.moreActions")}: ${section.name}`} data-app-tooltip-disabled="true" aria-haspopup="menu" aria-expanded={sectionContextMenu?.target.kind === "section" && sectionContextMenu.target.section.id === section.id} onclick={(event) => void toggleSectionContextMenu(event, { kind: "section", section })}><EllipsisVertical size={14} /></button>
              {/if}
            </div>
            {#if !section.collapsed}
              {#each sectionChannels(section) as channel (channel.id)}{@render ChannelRow({ channel })}{/each}
            {/if}
          </section>
        {/each}
        {#if projects.selectedProjectId && !query.trim()}
          <section class="channel-section" aria-label={t("collaboration.privateChat.section")} data-chat-direct-section>
            <div class="section-heading">
              <button type="button" class="section-toggle" class:collapsed={directCollapsed} aria-label={sectionToggleLabel(t("collaboration.privateChat.section"), directCollapsed)} aria-expanded={!directCollapsed} onclick={() => { directCollapsed = !directCollapsed; }} oncontextmenu={(event) => openSectionMenuFromHeading(event, { kind: "direct" })}>
                <span use:overflowTooltip={t("collaboration.privateChat.section")}>{t("collaboration.privateChat.section")}</span>
                {#if directCollapsed}<ChevronRight class="section-chevron" size={13} />{:else}<ChevronDown class="section-chevron" size={13} />{/if}
              </button>
              <button bind:this={directAddButton} type="button" class="section-create-action" class:cursor-not-allowed={directNotShared} aria-label={t("collaboration.privateChat.openDirect")} aria-haspopup="dialog" aria-describedby={canStartDirect ? undefined : directUnavailableId} data-app-tooltip={t(directNotShared ? "collaboration.privateChat.notShared" : "collaboration.privateChat.openDirect")} aria-expanded={canStartDirect ? directPickerAnchor !== null : undefined} aria-disabled={directNotShared || undefined} disabled={!canStartDirect && !directNotShared} onclick={(event) => { if (!canStartDirect) return; if (directPickerAnchor) directPickerAnchor = null; else openNewDirect(event.currentTarget); }}><Plus size={13} /></button>
              {#if directNotShared}<span id={directUnavailableId} class="sr-only">{t("collaboration.privateChat.notShared")}</span>{/if}
              <button type="button" class="explorer-icon explorer-row-action" aria-label={`${t("chat.moreActions")}: ${t("collaboration.privateChat.section")}`} data-app-tooltip-disabled="true" aria-haspopup="menu" aria-expanded={sectionContextMenu?.target.kind === "direct"} onclick={(event) => void toggleSectionContextMenu(event, { kind: "direct" })}><EllipsisVertical size={14} /></button>
            </div>
            <ChatPrivateConversationsSection part="direct" projectId={projects.selectedProjectId} selectedChannelId={chat.channelArchiveOpen ? null : chat.selectedChannelId} selectedDirectConversationId={chat.directConversation?.conversationId ?? null} collapsed={directCollapsed} setupReport={directSetupReport} onSetupReportUsed={() => { directSetupReport = null; }} unavailableId={directUnavailableId} privateRow={PrivateRow} onOpenChannel={(channelId) => void selectChannel(channelId)} onOpenDirect={openDirect} onDiscarded={leaveDiscarded} />
          </section>
        {/if}
        {#if !query}
          <SharedWithMeSection kinds={["chat_channel"]} isHere={(row) => chat.activeChannels.some((channel) => channel.id === row.rootKey)} onOpen={(row) => void selectChannel(row.rootKey)} />
        {/if}
      </div>
{/snippet}

{#snippet railMenus()}
{#if sectionContextMenu && TOUCH_MENUS}
  <ActionSheet title={sectionMenuTitle(sectionContextMenu.target)} onClose={closeSectionContextMenu} class="section-context-menu">{@render sectionMenuRows(sectionContextMenu.target)}</ActionSheet>
{:else if sectionContextMenu}
  <div
    bind:this={sectionContextMenuElement}
    class="section-context-menu surface-floating surface-floating-body fixed z-90 w-floating-sm"
    class:explorer-touch={panel}
    role="menu"
    tabindex="-1"
    style={`left:${sectionContextMenu.x}px;top:${sectionContextMenu.y}px`}
    data-app-floating-surface
    onkeydown={(event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        closeSectionContextMenu();
        sectionMenuTrigger?.focus();
      }
    }}
  >
    {@render sectionMenuRows(sectionContextMenu.target)}
  </div>
{/if}

{#if channelContextMenu && TOUCH_MENUS}
  <ActionSheet title={moveMenuOpen ? t("chat.channels.moveTo") : channelContextMenu.channel.name} onClose={closeChannelContextMenu} onBack={moveMenuOpen ? hideMoveMenu : undefined} class="channel-context-menu">
    {#if moveMenuOpen}{@render moveTargetRows()}{:else}{@render channelMenuRows(channelContextMenu.channel)}{/if}
  </ActionSheet>
{:else if channelContextMenu}
  <div
    bind:this={channelContextMenuElement}
    class="channel-context-menu surface-floating surface-floating-body fixed z-90 w-floating-sm"
    class:explorer-touch={panel}
    role="menu"
    tabindex="-1"
    style={`left:${channelContextMenu.x}px;top:${channelContextMenu.y}px`}
    data-app-floating-surface
    onkeydown={(event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        closeChannelContextMenu();
        channelMenuTrigger?.focus();
      }
    }}
    onscroll={hideMoveMenu}
  >
    {@render channelMenuRows(channelContextMenu.channel)}
  </div>
{/if}

{#if directPickerAnchor && canStartDirect && projects.selectedProjectId}
  <ChatNewDirectPicker projectId={projects.selectedProjectId} anchor={directPickerAnchor} onOpened={openPickedDirect} onClose={() => { directPickerAnchor = null; }} />
{/if}

{#if privateRowMenu && TOUCH_MENUS}
  <ActionSheet title={privateRowMenu.title} onClose={closePrivateRowMenu} class="private-row-menu">{@render privateRowMenuRows(privateRowMenu.actions)}</ActionSheet>
{:else if privateRowMenu}
  <div
    bind:this={privateRowMenuElement}
    class="private-row-menu surface-floating surface-floating-body fixed z-90 w-floating-sm"
    class:explorer-touch={panel}
    role="menu"
    tabindex="-1"
    style={`left:${privateRowMenu.x}px;top:${privateRowMenu.y}px`}
    data-app-floating-surface
    onkeydown={(event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        closePrivateRowMenu();
        privateRowMenuTrigger?.focus();
      }
    }}
  >
    {@render privateRowMenuRows(privateRowMenu.actions)}
  </div>
{/if}
{/snippet}

{#snippet sectionMenuRows(target: SectionMenuTarget)}
    {#if target.kind === "channels"}
      <button type="button" role="menuitem" disabled={!projects.selectedProjectId} class="menu-item" onclick={createSectionFromContextMenu}><FolderPlus class="size-4" /><span>{t("chat.channels.newSection")}</span></button>
    {:else if target.kind === "direct"}
      <button type="button" role="menuitem" disabled={!canStartDirect} class="menu-item" onclick={() => openNewDirect(sectionMenuTrigger)}><MessageSquarePlus class="size-4" /><span>{t("collaboration.privateChat.openDirect")}</span></button>
    {:else}
      {@const sectionStarred = target.section.starred === true}
      <button type="button" role="menuitem" class="menu-item" onclick={renameSectionFromContextMenu}><Pencil class="size-4" /><span>{t("chat.rename")}</span></button>
      <button type="button" role="menuitem" class="menu-item" onclick={toggleSectionStarFromContextMenu}><Star class={sectionStarred ? "size-4 fill-current text-primary" : "size-4"} /><span>{sectionStarred ? t("common.removeFromFavorites") : t("common.addToFavorites")}</span></button>
      {#if customOrderActive}
        {@const sectionId = target.section.id}
        <MoveStepMenuItems
          canMoveUp={sectionDrag.canMove(sectionId, -1)}
          canMoveDown={sectionDrag.canMove(sectionId, 1)}
          onMove={(step) => sectionDrag.move(sectionId, step)}
          onClose={closeSectionContextMenu}
        />
      {/if}
      <button type="button" role="menuitem" class="menu-item menu-item-destructive" onclick={deleteSectionFromContextMenu}><Trash2 class="size-4" /><span>{t("chat.channels.deleteSectionConfirm")}</span></button>
    {/if}
{/snippet}

{#snippet channelMenuRows(channel: ChatChannelRead)}
    {@const channelStarred = chatSidebarOrder.isChannelStarred(channel.id)}
    {#if canOpenChannelTabs}<button type="button" role="menuitem" class="menu-item" onclick={openChannelInNewTabFromContextMenu}><AppWindow class="size-4" /><span>{t("titleBar.tab.openInNewTab")}</span></button>{/if}
    <button type="button" role="menuitem" class="menu-item" onclick={editChannelFromContextMenu}><Pencil class="size-4" /><span>{t("chat.channels.edit")}</span></button>
    <button type="button" role="menuitem" class="menu-item" onclick={() => void openNotesFromContextMenu()}><StickyNote class="size-4" /><span>{t("chat.channelNotes.open")}</span></button>
    {#if listsAmongProjectChannels(channel) && TOUCH_MENUS}
      <button type="button" role="menuitem" class="menu-item" onclick={() => { moveMenuOpen = true; }}><FolderInput class="size-4" /><span class="min-w-0 flex-1 truncate">{t("chat.channels.moveTo")}</span><ChevronRight class="size-4" /></button>
    {:else if listsAmongProjectChannels(channel)}
    <div
      role="group"
      aria-label={t("chat.channels.moveTo")}
      onpointerenter={(event) => { if (event.pointerType !== "touch") scheduleMoveMenu(true); }}
      onpointerleave={(event) => { if (event.pointerType !== "touch") scheduleMoveMenu(false); }}
      onfocusout={(event) => { if (!(event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))) hideMoveMenu(); }}
    >
      <button bind:this={moveMenuTrigger} type="button" role="menuitem" aria-haspopup="menu" aria-expanded={moveMenuOpen} class="menu-item" onfocus={() => void showMoveMenu()} onclick={() => void showMoveMenu(true)} onkeydown={(event) => { if (event.key === "ArrowRight") { event.preventDefault(); void showMoveMenu(true); } }}><FolderInput class="size-4" /><span class="min-w-0 flex-1 truncate">{t("chat.channels.moveTo")}</span><ChevronRight class="size-4" /></button>
      {#if moveMenuOpen}
        <div
          bind:this={moveMenuElement}
          class="channel-move-menu surface-floating fixed z-100 flex w-floating-sm flex-col overflow-hidden"
          class:invisible={moveMenuPosition === null}
          role="menu"
          tabindex="-1"
          aria-label={t("chat.channels.moveTo")}
          style={`left:${moveMenuPosition?.x ?? -9999}px;top:${moveMenuPosition?.y ?? -9999}px`}
          onkeydown={(event) => { if (event.key === "ArrowLeft") { event.preventDefault(); event.stopPropagation(); hideMoveMenu(); moveMenuTrigger?.focus(); } }}
        >
          <div class="surface-floating-body min-h-0 flex-1 overflow-y-auto" use:scrollEdgeFadeAction>
            {@render moveTargetRows()}
          </div>
        </div>
      {/if}
    </div>
    {/if}
    <button type="button" role="menuitem" class="menu-item" onclick={toggleChannelStarFromContextMenu}><Star class={channelStarred ? "size-4 fill-current text-primary" : "size-4"} /><span>{channelStarred ? t("common.removeFromFavorites") : t("common.addToFavorites")}</span></button>
    {#if customOrderActive && listsAmongProjectChannels(channel)}
      {@const channelId = channel.id}
      <MoveStepMenuItems
        canMoveUp={steppedBy(channelSiblings.get(channelId) ?? [], channelId, -1) !== null}
        canMoveDown={steppedBy(channelSiblings.get(channelId) ?? [], channelId, 1) !== null}
        onMove={(step) => moveChannelStep(channelId, step)}
        onClose={closeChannelContextMenu}
      />
    {/if}
    <button type="button" role="menuitem" class="menu-item menu-item-destructive" onclick={archiveChannelFromContextMenu}><Archive class="size-4" /><span>{t("chat.archive")}</span></button>
{/snippet}

{#snippet moveTargetRows()}
  <button type="button" role="menuitem" class="menu-item" onclick={() => moveChannelFromContextMenu(null)}><Hash class="size-4" /><span class="min-w-0 truncate">{t("chat.channels.defaultSection")}</span></button>
  {#each orderedSections as section (section.id)}<button type="button" role="menuitem" class="menu-item" onclick={() => moveChannelFromContextMenu(section.id)}><Folder class="size-4" /><span class="min-w-0 truncate">{section.name}</span></button>{/each}
{/snippet}

{#snippet privateRowMenuRows(actions: PrivateRowAction[])}
    {#each actions as action (action.kind)}
      <button type="button" role="menuitem" class="menu-item" class:menu-item-destructive={action.kind === "discard"} onclick={() => runPrivateRowAction(action)}>
        {#if action.kind === "block" || action.kind === "unblock"}<Ban class="size-4" />{:else if action.kind === "dismiss"}<X class="size-4" />{:else}<Trash2 class="size-4" />{/if}
        <span>{action.label}</span>
      </button>
    {/each}
{/snippet}

{#snippet PrivateRow(row: PrivateRowArgs)}
  {@const menuKey = row.conversationId ?? `start:${row.startId ?? ""}`}
  <div class="channel-row-group explorer-row" class:explorer-selected={row.selected} role="group" aria-label={row.title} data-private-conversation-id={row.conversationId ?? undefined} data-private-start-id={row.startId ?? undefined}>
    {#snippet rowContent()}
      {#if row.kind === "channel"}
        <Lock size={COMPACT_IDENTITY_ICON_SIZE} strokeWidth={COMPACT_IDENTITY_ICON_STROKE_WIDTH} class="explorer-row-icon" aria-label={t("collaboration.privateChat.kind.channel")} />
      {:else}
        <UserRound size={COMPACT_IDENTITY_ICON_SIZE} strokeWidth={COMPACT_IDENTITY_ICON_STROKE_WIDTH} class="explorer-row-icon" aria-label={t("collaboration.privateChat.kind.direct")} />
      {/if}
      <span class="min-w-0 flex-1 truncate" use:overflowTooltip={row.title}>{row.title}</span>
      {#if row.blocked}
        <span class="blocked-mark" title={t("collaboration.privateChat.blocked")} data-direct-blocked><Ban size={12} aria-label={t("collaboration.privateChat.blocked")} /></span>
      {:else if row.unreadCount > 0}
        <span class="unread-count" aria-label={t("chat.channels.unreadCount", row.unreadCount)} data-direct-unread>{row.unreadCount}</span>
      {/if}
    {/snippet}
    {#if row.onOpen}
      {@const open = row.onOpen}
      <button type="button" class="channel-row explorer-row-label" aria-current={row.selected ? "page" : undefined} onclick={open} oncontextmenu={(event) => void openPrivateRowMenu(event, menuKey, row.title, row.actions)}>{@render rowContent()}</button>
    {:else}
      <span class="channel-row explorer-row-label">{@render rowContent()}</span>
    {/if}
    {#if row.extra}<span class="channel-row-extra">{@render row.extra()}</span>{/if}
    {#if row.actions.length > 0}
      <span class="explorer-row-trailing">
        <button type="button" class="explorer-icon explorer-row-action" aria-label={`${row.kind === "channel" ? t("chat.channels.actions") : t("collaboration.privateChat.directActions")}: ${row.title}`} data-app-tooltip-disabled="true" aria-haspopup="menu" aria-expanded={privateRowMenu?.key === menuKey} onclick={(event) => void openPrivateRowMenu(event, menuKey, row.title, row.actions)}><EllipsisVertical size={14} /></button>
      </span>
    {/if}
  </div>
{/snippet}

{#snippet ChannelRow({ channel, extra }: { channel: ChatChannelRead; extra?: Snippet })}
  {@const attention = channelAttentionMarker(channel.attentionState)}
  {@const unread = channelUnreadBadge(channel)}
  {@const reorderable = listsAmongProjectChannels(channel)}
  <div class="channel-row-group explorer-row" class:explorer-selected={chat.selectedChannelId === channel.id && !chat.channelArchiveOpen} role="group" aria-label={channel.name} data-chat-channel-id={channel.id} class:rail-touch-dragged={reorderable && draggedChannelId === channel.id && channelTouchPress !== null} onpointerdown={reorderable ? (event) => handleChannelPointerDown(event, channel.id) : undefined} class:rail-reorder-before={reorderable && reorderLine(channel.id, "before")} class:rail-reorder-after={reorderable && reorderLine(channel.id, "after")} draggable={reorderable} ondragstart={reorderable ? (event) => beginDrag(event, channel.id) : undefined} ondragend={reorderable ? clearRailDrag : undefined} ondragover={reorderable ? (event) => handleChannelDragOver(event, channel.id) : undefined} ondrop={reorderable ? (event) => handleChannelDrop(event, channel.id) : undefined}>
    <button type="button" class="channel-row explorer-row-label" class:selected={chat.selectedChannelId === channel.id && !chat.channelArchiveOpen} aria-current={chat.selectedChannelId === channel.id && !chat.channelArchiveOpen ? "page" : undefined} onmousedown={preventMiddleClickAutoscroll} onclick={(event) => handleChannelRowClick(event, channel)} onauxclick={(event) => handleChannelRowClick(event, channel)} oncontextmenu={(event) => void openChannelContextMenu(event, channel)}>
      {#if reorderable}<Hash size={COMPACT_IDENTITY_ICON_SIZE} strokeWidth={COMPACT_IDENTITY_ICON_STROKE_WIDTH} class="explorer-row-icon" />{:else}<Lock size={COMPACT_IDENTITY_ICON_SIZE} strokeWidth={COMPACT_IDENTITY_ICON_STROKE_WIDTH} class="explorer-row-icon" aria-label={t("collaboration.privateChat.kind.channel")} />{/if}
      <span class="min-w-0 flex-1 truncate" use:overflowTooltip={channel.name}>{channel.name}</span>
      <SharedBadge scope={{ kind: "chat_channel", rootKey: channel.id }} />
      {#if attention}<span class="attention-marker" role="img" data-attention={attention} aria-label={t(`chat.reviewQueue.attention.${attention}`)}></span>{/if}
      {#if unread.count > 0}<span class="unread-count" aria-label={t("chat.channels.unreadCount", unread.count)}>{unread.count}</span>{/if}
      {#if unread.failure}<span class="failure-marker" role="img" aria-label={t("chat.channels.unseenFailure")} data-chat-unseen-failure></span>{/if}
    </button>
    {#if extra}<span class="channel-row-extra">{@render extra()}</span>{/if}
    <span class="explorer-row-trailing">
      {#if chatSidebarOrder.isChannelStarred(channel.id)}<ExplorerRowStar />{/if}
      <button type="button" class="explorer-icon explorer-row-action" aria-label={`${t("chat.channels.actions")}: ${channel.name}`} data-app-tooltip-disabled="true" aria-haspopup="menu" aria-expanded={channelContextMenu?.channel.id === channel.id} onclick={(event) => void openChannelContextMenu(event, channel)}><EllipsisVertical size={14} /></button>
    </span>
  </div>
{/snippet}

{#snippet privateChannelRow({ channelId, extra, fallback }: PrivateChannelRowArgs)}
  {@const channel = chat.activeChannels.find((candidate) => candidate.id === channelId)}
  {#if channel}{@render ChannelRow({ channel, extra })}{:else}{@render fallback()}{/if}
{/snippet}

{#snippet railDialogs()}
{#if setupChannel !== undefined && SetupDialog}
  {@const LoadedSetupDialog = SetupDialog}
  <LoadedSetupDialog channel={setupChannel} sections={orderedSections} initialSectionId={setupSectionId} onSaved={savedChannel} onCancel={() => { setupChannel = undefined; setupSectionId = null; }} />
{/if}

{#if archiveCandidate}<ConfirmDialog title={t("chat.channels.archiveConfirmTitle", archiveCandidate.name)} message={t("chat.channels.archiveConfirmMessage")} confirmLabel={t("chat.archive")} cancelLabel={t("chat.cancel")} onConfirm={() => void confirmArchive()} onCancel={() => { archiveCandidate = null; }} />{/if}
{#if deleteSectionCandidate}<ConfirmDialog title={t("chat.channels.deleteSectionTitle", deleteSectionCandidate.name)} message={t("chat.channels.deleteSectionMessage")} confirmLabel={t("chat.channels.deleteSectionConfirm")} cancelLabel={t("chat.cancel")} onConfirm={confirmDeleteSection} onCancel={() => { deleteSectionCandidate = null; }} />{/if}
{/snippet}

<style>
  .channel-section + .channel-section { margin-top: 0.5rem; }
  .channel-row-extra { display: flex; min-width: 0; flex: 0 1 auto; align-items: center; gap: 0.125rem; }
  .message-results { margin-block:0.3rem 0.45rem; border-bottom:1px solid var(--border); padding-bottom:0.45rem; }
  .message-result { display:grid; width:100%; gap:0.18rem; border-radius:0.4rem; padding:0.42rem 0.5rem; text-align:left; }
  .message-result:hover,.message-result:focus-visible { background:var(--explorer-icon-hover, var(--accent)); }
  .message-result > span:first-child { display:flex; min-width:0; align-items:baseline; gap:0.35rem; }
  .message-result strong { flex:0 0 auto; font-size: calc(0.72rem * var(--type-scale)); }
  .message-result small { min-width:0; overflow:hidden; color:var(--muted-foreground); font-size: calc(0.6rem * var(--type-scale)); text-overflow:ellipsis; white-space:nowrap; }
  .message-result > span:last-child { display:-webkit-box; overflow:hidden; color:var(--muted-foreground); font-size: calc(0.68rem * var(--type-scale)); line-height: calc(1rem * var(--type-scale)); -webkit-box-orient:vertical; -webkit-line-clamp:2; line-clamp:2; }
  .section-heading { --section-heading-gap: 0.2rem; --section-heading-inset: 0.5rem; display: flex; min-height: var(--explorer-row-height); align-items: center; gap: var(--section-heading-gap); padding-inline: var(--section-heading-inset); color: var(--muted-foreground); }
  .channel-section > .section-heading { padding-inline-end: 0; }
  .section-heading.section-renaming { border-radius: var(--explorer-row-radius); background: var(--explorer-row-hover, color-mix(in oklab, var(--accent) 50%, transparent)); }
  .section-rename-input { min-width: 0; width: 0; flex: 1; min-height: var(--explorer-action-size); border: 0; background: transparent; color: var(--foreground); caret-color: var(--primary); font: inherit; outline: none; }
  .section-rename-control { color: var(--foreground); }
  .section-heading > .section-rename-control:last-child { margin-inline-end: var(--explorer-row-action-end-inset); }
  .section-heading > button { display: flex; min-width: var(--explorer-action-size); min-height: var(--explorer-action-size); align-items: center; justify-content: center; gap: 0.2rem; border-radius: var(--explorer-row-radius); }
  .section-heading > .section-create-action { margin-inline-end: calc(-1 * var(--section-heading-gap)); }
  .section-heading > .section-create-action:is(:hover, :focus-visible) { background: transparent; color: var(--foreground); }
  .channel-section > .section-heading > .explorer-row-action { margin-inline-end: 0; opacity: 1; }
  .section-heading > :is(.section-toggle, .section-rename-control):active { background: var(--explorer-icon-hover, var(--accent)); color: var(--foreground); }
  @media (hover: hover) { .section-heading > :is(.section-toggle, .section-rename-control):hover { background: var(--explorer-icon-hover, var(--accent)); color: var(--foreground); } }
  .section-heading > .section-toggle { min-width: 0; flex: 1; justify-content: flex-start; margin-inline-start: calc(-1 * var(--section-heading-inset)); padding-inline: var(--section-heading-inset); border-radius: var(--explorer-row-radius); }
  .section-toggle > span { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .section-toggle :global(.section-chevron) { flex: 0 0 auto; transition: opacity 120ms ease; }
  .section-context-menu, .channel-context-menu { max-height: min(22rem, calc(100vh - 4rem)); overflow-y: auto; }
  .channel-move-menu { max-height: min(22rem, calc(100vh - 4rem)); }
  .section-context-menu.explorer-touch button, .channel-context-menu.explorer-touch button { min-height: var(--touch-target-min); }
  .channel-row-group { position: relative; display: flex; min-width: 0; align-items: center; }
  .channel-section { position: relative; }
  .rail-reorder-before::before, .rail-reorder-after::after { position: absolute; right: 0.5rem; left: 0.5rem; z-index: 1; height: 2px; border-radius: 1px; background: var(--primary); content: ""; pointer-events: none; }
  .channel-row-group.rail-reorder-before::before { top: -1px; }
  .channel-row-group.rail-reorder-after::after { bottom: -1px; }
  .rail-touch-dragged { opacity: 0.5; }
  .rail-drop-section > .section-heading { border-radius: var(--explorer-row-radius); background: var(--explorer-row-highlight); }
  .channel-row { display: flex; width: 100%; min-width: 0; min-height: var(--explorer-row-height); align-items: center; gap: 0.375rem; border-radius: var(--explorer-row-radius); padding: var(--explorer-row-padding) 0.5rem; color: var(--foreground); text-align: left; }
  .channel-row-group .channel-row { flex: 1; }
  .explorer-touch .section-heading > button { min-width: var(--explorer-row-height); min-height: var(--explorer-row-height); }
  .explorer-touch .section-heading > .section-toggle { min-width: 0; }
  /* A phone heading only folds its section, so pressing it shows no highlight. */
  .explorer-touch .section-heading > .section-toggle:is(:hover, :active) { background: transparent; color: inherit; }
  /* Touch headings keep the row action end inset, so their actions line up with the channel rows below. */
  .explorer-touch .channel-section > .section-heading > .explorer-row-action { margin-inline-end: var(--explorer-row-action-end-inset); }
  .channel-loading { padding-right: 0.55rem; opacity: 0.72; }
  .attention-marker { flex: 0 0 auto; width: 0.45rem; height: 0.45rem; border-radius: 999px; background: var(--primary); }
  .unread-count { flex: 0 0 auto; color: var(--muted-foreground); font-size: calc(0.68rem * var(--type-scale)); font-variant-numeric: tabular-nums; }
  .failure-marker { flex: 0 0 auto; width: 0.45rem; height: 0.45rem; border-radius: 999px; background: var(--destructive); }
  .blocked-mark { display: flex; flex: 0 0 auto; color: var(--muted-foreground); }
</style>
