<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import Ban from "@lucide/svelte/icons/ban";
  import Clock3 from "@lucide/svelte/icons/clock-3";
  import FileText from "@lucide/svelte/icons/file-text";
  import Image from "@lucide/svelte/icons/image";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Lock from "@lucide/svelte/icons/lock";
  import Plus from "@lucide/svelte/icons/plus";
  import Smile from "@lucide/svelte/icons/smile";
  import {
    importChatImage,
    importChatTextSnippet,
    listChatConversationPeople,
    listChatNavigationChannels,
    searchChatReferenceItems,
    listScheduledChatDirectMessages,
    pickChatImages,
    deleteChatMessage,
    toggleChatMessageReaction,
    editChatMessage,
    postChatDirectMessage,
    readChatDirectConversationPage,
    readChatAttachments,
    readChatProjectPrimaryWorkingFolder,
    scheduleChatDirectMessage,
    setChatDirectConversationRead,
  } from "$lib/api/chat";
  import {
    finishPrivateConversation,
    listPrivateConversations,
    normalizeCollaborationError,
    onCollaborationChanged,
    type CollaborationErrorCode,
  } from "$lib/api/collaboration";
  import { normalizeContactsError, type ContactsErrorCode } from "$lib/api/contacts";
  import { contactsMutationErrorKey } from "$lib/contacts/presentation";
  import { listenSyncApplied } from "$lib/api/sync";
  import type {
    ChatAttachmentRead,
    ChatChannelRead,
    ChatDirectPosting,
    ChatMessageRead,
    ChatMessageReference,
    ChatRecurrenceSpec,
    ChatScheduledMessageRead,
    PostDirectMessageRequest,
    ProjectWorkingFolderId,
  } from "$lib/chat/contracts";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { composerAttachmentChipNames, projectAttachmentFolderId } from "$lib/chat/composer/composer-attachments";
  import { CHAT_IMAGE_CONTENT_TYPES, CHAT_IMAGE_LIMIT, validateImageFiles } from "$lib/chat/composer/model";
  import { pastedTextLineCount, type ComposerTextNotice } from "$lib/chat/composer/paste";
  import {
    BLOCKED_DIRECT_MESSAGE_TOOLBAR_ACTIONS,
    DIRECT_MESSAGE_TOOLBAR_ACTIONS,
    OWN_DIRECT_MESSAGE_TOOLBAR_ACTIONS,
  } from "$lib/chat/timeline/message-action-target";
  import { isOwnMessage } from "$lib/chat/timeline/organizational-message-model";
  import { parseProjectIcon } from "$lib/projects/icons/values";
  import { ChatComposerEditor, type ChatComposerEditorChange } from "$lib/chat/composer/editor";
  import {
    chatReferenceTriggerAtCaret,
    rebaseChatMessageReferences,
    type ChatReferenceTrigger,
  } from "$lib/chat/composer/message-references";
  import {
    candidateReference,
    channelReferenceCandidates,
    hashReferenceCandidates,
    itemReferenceCandidates,
    firstPickerIndex,
    lastPickerIndex,
    nextPickerIndex,
    personReferenceCandidates,
    type ReferenceCandidate,
  } from "$lib/chat/composer/reference-candidates";
  import {
    chatComposerDocumentFromText,
    chatComposerDocumentVersioned,
    chatComposerMarkdown,
    chatComposerPlainText,
    chatMessageTooLarge,
    parseChatComposerDocument,
    replaceChatComposerText,
    type ChatComposerDocument,
    type ChatComposerSelection,
  } from "$lib/chat/composer/rich-text";
  import { chatErrorCode, chatErrorMessage } from "$lib/chat/error-presentation";
  import {
    directConversationReach,
    directConversationStanding,
    mergeDirectConversationPage,
    prependDirectConversationPage,
    privateConversationRow,
    directReadWait,
    type DirectConversationMessages,
  } from "$lib/chat/private-conversations";
  import { formatChatScheduledInstant } from "$lib/chat/composer/scheduled-delivery";
  import { CHAT_SYNC_TABLES } from "$lib/chat/sync-presentation";
  import { buildChannelFeedRows } from "$lib/chat/timeline/channel-feed-rows";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getWorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";
  import { useChat, type ChatDirectConversationTarget } from "$lib/stores/chat.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getDictation } from "$lib/stores/dictation.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { isAppFloatingSurfaceTarget } from "$lib/utils";
  import ChatComposerFrame from "$lib/components/chat/composer/ChatComposerFrame.svelte";
  import ChatComposerNotice from "$lib/components/chat/composer/ChatComposerNotice.svelte";
  import ChatReferencePickerMenu from "$lib/components/chat/composer/ChatReferencePickerMenu.svelte";
  import ChatScheduledEditBar from "$lib/components/chat/composer/ChatScheduledEditBar.svelte";
  import ChatScheduledMessagesSummary from "$lib/components/chat/composer/ChatScheduledMessagesSummary.svelte";
  import ChatScheduleMenuAnchor from "$lib/components/chat/composer/ChatScheduleMenuAnchor.svelte";
  import { chatComposerDock, type ChatComposerDockMetrics } from "$lib/components/chat/composer/composer-dock";
  import ChatOrganizationalMessage from "$lib/components/chat/timeline/ChatOrganizationalMessage.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";

  let { target }: { target: ChatDirectConversationTarget } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const chat = useChat();
  const projects = useProjects();
  const preferences = getPreferences();
  const dictation = getDictation();
  const contacts = getContacts();

  /** The read of the newest page, keyed by token so a late answer never replaces a newer one. */
  type LatestRead =
    | { phase: "loading"; token: number }
    | { phase: "loaded" }
    | { phase: "failed"; message: string };
  /** The read of an older page, keyed by token so a newest-page reload discards it. */
  type OlderRead =
    | { phase: "idle" }
    | { phase: "loading"; token: number }
    | { phase: "failed"; message: string };
  /**
   * The post of the current draft, named by its text and attachments. A failed post keeps its command id, so
   * retrying the same draft lands once even when the first attempt was stored before its answer was lost.
   */
  type Send =
    | { phase: "idle" }
    | { phase: "sending"; commandId: string; content: string }
    | { phase: "failed"; commandId: string; content: string; message: string };
  /**
   * The read of the project's primary working folder, which picks where attachments are imported; keyed by token so
   * a late answer for an earlier read is dropped.
   */
  type PrimaryFolderRead =
    | { phase: "loading"; token: number }
    | { phase: "loaded"; folderId: ProjectWorkingFolderId | null }
    | { phase: "failed"; message: string };
  /** Finishing the conversation's setup from the notice that says it reaches nobody yet. */
  type Finish =
    | { phase: "idle" }
    | { phase: "running" }
    | { phase: "failed"; code: CollaborationErrorCode };
  /**
   * Why the composer is closed, said in its place: the reader blocked the other person, the setup is unfinished, or
   * this person may only read.
   */
  type Closed = "partner_left" | "blocked" | "only_this_device" | "setting_up" | "not_added" | "read_only" | "unavailable";
  /** Unblocking the other person from the line that replaces the composer, keyed by the person it acts on. */
  type Unblock =
    | { phase: "idle" }
    | { phase: "saving"; personKey: string }
    | { phase: "failed"; personKey: string; code: ContactsErrorCode };
  /**
   * A scheduled or posted message loaded into the editor in place of the draft, which stays saved with its delivery
   * choice so ending the edit puts it back. The message's attachments are read before it can be saved.
   */
  type MessageEdit = {
    phase: "loading" | "ready" | "saving";
    draftScheduledFor: string | null;
    draftRecurrence: ChatRecurrenceSpec | null;
  } & (
    | { kind: "scheduled"; message: ChatScheduledMessageRead }
    | { kind: "posted"; message: ChatMessageRead }
  );

  /** The id of the message an edit holds, a scheduled message id or a posted message item id. */
  function editedMessageId(edit: MessageEdit | null): string | null {
    if (!edit) return null;
    return edit.kind === "scheduled" ? edit.message.id : edit.message.itemId;
  }

  /**
   * The `#` picker for the project's channels, keyed by token so a late read never fills a newer query; a failed
   * read keeps the picker open with its error and a retry.
   */
  type ChannelPicker =
    | { phase: "closed" }
    | { phase: "loading"; trigger: ChatReferenceTrigger; token: number; entries: readonly ReferenceCandidate[]; index: number }
    | { phase: "ready"; trigger: ChatReferenceTrigger; entries: readonly ReferenceCandidate[]; index: number }
    | { phase: "failed"; trigger: ChatReferenceTrigger; message: string };

  /** Text entry focuses on mount only where a keyboard is expected, so a touch layout does not raise one unasked. */
  const focusEditorOnMount = BUILD_PLATFORM_PROFILE.shell === "desktop";
  /** Whether this device binds working folders itself and opens the system image dialog, as desktops do. */
  const localExecution = platformHasCapability(BUILD_PLATFORM_PROFILE, "chat.local-execution");
  const savedDraft = untrack(() => chat.directDraft(target.conversationId));

  let shown = $state.raw<DirectConversationMessages | null>(null);
  let latest = $state.raw<LatestRead>({ phase: "loading", token: 0 });
  let older = $state.raw<OlderRead>({ phase: "idle" });
  let send = $state.raw<Send>({ phase: "idle" });
  let finish = $state.raw<Finish>({ phase: "idle" });
  let posting = $state<ChatDirectPosting | null>(null);
  let draft = $state.raw<ChatComposerDocument>(savedDraft?.document ?? chatComposerDocumentFromText(""));
  let draftMarkdown = $state(savedDraft?.markdown ?? "");
  let draftReferences = $state.raw<readonly ChatMessageReference[]>(savedDraft?.references ?? []);
  let picker = $state.raw<ChannelPicker>({ phase: "closed" });
  let pickerToken = 0;
  let pickerRoot = $state<HTMLDivElement | null>(null);
  let composerRoot = $state<HTMLDivElement | null>(null);
  let attachments = $state.raw<readonly ChatAttachmentRead[]>(savedDraft?.attachments ?? []);
  let primaryFolder = $state.raw<PrimaryFolderRead>({ phase: "loading", token: 0 });
  let attachError = $state<string | null>(null);
  /** When the draft is sent instead of at once, and its repeat rule; neither is kept with the saved draft. */
  let scheduledFor = $state<string | null>(null);
  let scheduledRecurrence = $state.raw<ChatRecurrenceSpec | null>(null);
  let scheduleMenuOpen = $state(false);
  let scheduledMessagesOpen = $state(false);
  let scheduledMessages = $state.raw<ChatScheduledMessageRead[]>([]);
  let messageEdit = $state.raw<MessageEdit | null>(null);
  let scheduleError = $state<string | null>(null);
  let scheduledToken = 0;
  /** The scheduled messages version this view last reread for, so a send or cancel made anywhere here rereads once. */
  let seenScheduledVersion = untrack(() => chat.scheduledMessagesVersion);
  /** The editor selection, kept while focus is in the emoji picker so a picked emoji lands where the caret was. */
  let selection: ChatComposerSelection = { start: 0, end: 0 };
  let EmojiPicker = $state<typeof import("$lib/components/icon-picker/IconPicker.svelte").default | null>(null);
  /** The system image picker used where there is no native file dialog. */
  let imageInput = $state<HTMLInputElement | null>(null);
  let destroyed = false;
  let refusal = $state<string | null>(null);
  let textNotice = $state<ComposerTextNotice | null>(null);
  let editorRoot: HTMLDivElement | undefined = $state();
  let editor: ChatComposerEditor | null = null;
  let feed: HTMLDivElement | undefined = $state();
  let dockHeight = $state(0);
  let nextToken = 0;
  let standingToken = 0;

  const messages = $derived(shown?.messages ?? []);
  const rows = $derived(buildChannelFeedRows(messages, -1, 0, localization.locale));
  const tooLarge = $derived(chatMessageTooLarge(draftMarkdown));
  const hasContent = $derived(chatComposerPlainText(draft).trim().length > 0 || attachments.length > 0);
  const chipNames = $derived(composerAttachmentChipNames(attachments));
  /** The working folder attachments are imported into, or `null` while it is read or when the project has none here. */
  const attachFolderId = $derived(primaryFolder.phase === "loaded"
    ? projectAttachmentFolderId({
      projectId: target.projectId,
      localExecution,
      primaryFolderId: primaryFolder.folderId,
      workingFolders: chat.workingFolders,
    })
    : null);
  /** Why attaching is unavailable once the folder read has settled, said on the attach button and on a drop. */
  const attachUnavailable = $derived(primaryFolder.phase === "loaded" && attachFolderId === null
    ? t("collaboration.privateChat.directAttachUnavailable")
    : null);
  const placeholder = $derived(t("chat.organization.messageChannel"));
  /** The block row of the other person when the reader blocked them, which replaces the composer with a way to unblock. */
  const blockedPartner = $derived.by(() => {
    const partnerKey = target.standing?.partnerKey ?? null;
    return partnerKey === null ? null : (contacts.blocked.find((contact) => contact.publicKey === partnerKey) ?? null);
  });
  /** Whether the other person left the project, which leaves the conversation read only for good. */
  const partnerLeft = $derived(target.standing?.partnerLeft === true);
  /** Whether a line replaces the composer: the other person left, or the reader blocked them. */
  const composerReplaced = $derived(partnerLeft || blockedPartner !== null);
  let unblockStep = $state.raw<Unblock>({ phase: "idle" });
  const unblockFailure = $derived(
    unblockStep.phase === "failed" && unblockStep.personKey === blockedPartner?.publicKey
      ? t(`contacts.list.error.${contactsMutationErrorKey(unblockStep.code)}`)
      : null,
  );
  /** What the composer says in its place, from the reader's blocks, the newest page's posting, and the sidebar's standing. */
  const closed = $derived.by((): Closed | null => {
    if (partnerLeft) return "partner_left";
    if (blockedPartner !== null) return "blocked";
    if (posting === "read_only" || posting === "unavailable") return posting;
    const reach = target.standing ? directConversationReach(target.standing) : null;
    if (reach) return reach;
    return posting === "pending" ? "setting_up" : null;
  });
  const closedMessage = $derived.by((): string | null => {
    switch (closed) {
      case "only_this_device": return t("collaboration.privateChat.directHeld", target.title);
      case "setting_up": return t("collaboration.privateChat.directSettingUp", target.title);
      case "not_added": return t("collaboration.privateChat.directNotAdded", target.title);
      case "read_only": return t("collaboration.privateChat.directReadOnly");
      case "unavailable": return t("collaboration.privateChat.directUnavailable");
      case "partner_left": case "blocked": case null: return null;
    }
  });
  const canFinish = $derived(
    target.standing?.canFinish === true && (closed === "only_this_device" || closed === "not_added"),
  );
  /** Whether the draft is on its way or a message edit is being saved. */
  const busy = $derived(send.phase === "sending" || messageEdit?.phase === "saving");
  const scheduleLabel = $derived(scheduledFor
    ? t("chat.organization.scheduleSelected", formatChatScheduledInstant(scheduledFor, localization.locale))
    : t("chat.organization.scheduleMessage"));
  const sendLabel = $derived.by((): string => {
    if (busy) return t("collaboration.privateChat.sending");
    if (messageEdit?.kind === "posted") return t("chat.composer.pendingInputs.save");
    if (messageEdit) return t("chat.organization.saveScheduledMessage");
    return scheduledFor ? t("chat.organization.scheduleMessage") : t("chat.composer.send");
  });

  const paneShown = getWorkspacePaneShown();
  /** Whether the feed was at its newest message when its pane was hidden, which it keeps meaning until it shows. */
  let hiddenAtEnd: boolean | null = null;

  $effect.pre(() => {
    if (paneShown()) return;
    untrack(() => {
      if (hiddenAtEnd === null) hiddenAtEnd = atEnd();
    });
  });

  // A feed that was at its newest message follows what arrived while hidden, and marks it read once seen.
  $effect(() => {
    if (!paneShown()) return;
    untrack(() => {
      const followEnd = hiddenAtEnd;
      hiddenAtEnd = null;
      if (followEnd) void scrollToEnd();
      markReadIfSeen();
    });
  });

  function atEnd(): boolean {
    if (hiddenAtEnd !== null) return hiddenAtEnd;
    if (!feed) return true;
    return feed.scrollHeight - feed.scrollTop - feed.clientHeight < 48;
  }

  async function scrollToEnd(): Promise<void> {
    await tick();
    if (feed) feed.scrollTop = feed.scrollHeight;
  }

  /** The conversation whose newest message is not seen yet, marked read once focus returns or the reader reaches it. */
  let unseen: string | null = null;

  /**
   * Moves this person's read cursor to the newest message shown once the reader has seen it: in view, in a focused
   * window. Otherwise it waits, so a message that arrives unseen or below the reader still counts as unread and still
   * notifies. A failed write only leaves the conversation counted as unread, which the next read retries, so it is
   * logged rather than shown.
   */
  function markRead(conversationId: string, latestInView: boolean): void {
    if (directReadWait({ focused: document.hasFocus() && paneShown(), latestInView }) !== "none") {
      unseen = conversationId;
      return;
    }
    unseen = null;
    setChatDirectConversationRead(conversationId).catch((error: unknown) => {
      console.error("Marking the direct conversation read failed", error);
    });
  }

  /** Reads the newest page and keeps the older pages it still reaches. */
  function loadLatest(): void {
    const token = ++nextToken;
    const conversationId = target.conversationId;
    const followEnd = shown === null || atEnd();
    latest = { phase: "loading", token };
    if (older.phase === "loading") older = { phase: "idle" };
    readChatDirectConversationPage(conversationId).then(
      (page) => {
        if (latest.phase !== "loading" || latest.token !== token) return;
        shown = mergeDirectConversationPage(shown ?? { messages: [], previousCursor: null }, page);
        posting = page.posting;
        latest = { phase: "loaded" };
        if (followEnd) void scrollToEnd();
        if (page.messages.length > 0) markRead(conversationId, followEnd);
      },
      (error: unknown) => {
        if (latest.phase !== "loading" || latest.token !== token) return;
        if (chatErrorCode(error) === "not_found") {
          void chat.leaveDirectConversation(conversationId);
          return;
        }
        latest = { phase: "failed", message: chatErrorMessage(error, t("collaboration.privateChat.directLoadFailed")) };
      },
    );
  }

  function loadOlder(): void {
    const cursor = shown?.previousCursor ?? null;
    if (cursor === null || older.phase === "loading") return;
    const token = ++nextToken;
    const before = feed ? feed.scrollHeight - feed.scrollTop : 0;
    older = { phase: "loading", token };
    readChatDirectConversationPage(target.conversationId, cursor).then(
      async (page) => {
        if (older.phase !== "loading" || older.token !== token || shown === null) return;
        shown = prependDirectConversationPage(shown, page);
        older = { phase: "idle" };
        await tick();
        if (feed) feed.scrollTop = feed.scrollHeight - before;
      },
      (error: unknown) => {
        if (older.phase !== "loading" || older.token !== token) return;
        older = { phase: "failed", message: chatErrorMessage(error, t("collaboration.privateChat.directLoadFailed")) };
      },
    );
  }

  /** Reloads the newest page when the conversation may have changed, unless a reload is already running. */
  function refresh(): void {
    if (latest.phase === "loading") return;
    loadLatest();
  }

  /**
   * Rereads where the conversation's setup stands, so the header and the composer follow a finish or a join made
   * anywhere, whether or not the rail is open. A failed read keeps the last standing, which the next change rereads.
   */
  function loadStanding(): void {
    const token = ++standingToken;
    const { conversationId, projectId } = target;
    listPrivateConversations(projectId).then(
      (view) => {
        if (token !== standingToken) return;
        const conversation = view.conversations.find((entry) => entry.conversationId === conversationId);
        if (!conversation) return;
        const row = privateConversationRow(conversation, t("collaboration.privateChat.unknownPerson"), view.projectShared && view.block === null);
        chat.updateDirectConversation(conversationId, row.title, directConversationStanding(row));
      },
      (error: unknown) => console.error("Read direct conversation standing failed", error),
    );
  }

  /**
   * Rereads the messages this person scheduled here. A failed read keeps the last list, which the next change
   * rereads, so it is logged rather than shown.
   */
  function loadScheduled(): void {
    const token = ++scheduledToken;
    listScheduledChatDirectMessages(target.conversationId).then(
      (messages) => {
        if (token === scheduledToken && !destroyed) scheduledMessages = messages;
      },
      (error: unknown) => console.error("Read scheduled direct messages failed", error),
    );
  }

  function refreshAll(): void {
    refresh();
    loadStanding();
    loadScheduled();
  }

  /** Names the draft by its text, links, attachments, and delivery, so a retry reuses a command id only for the same message. */
  function draftContent(): string {
    return JSON.stringify([draftMarkdown, draftReferences, attachments.map((attachment) => attachment.id), scheduledFor, scheduledRecurrence]);
  }

  function saveDraft(): void {
    // The draft set aside for a scheduled message edit stays as it was until the edit ends.
    if (messageEdit) return;
    chat.saveDirectDraft(target.conversationId, { document: draft, markdown: draftMarkdown, references: draftReferences, attachments });
    // An edited draft is another message, so a failed post of the earlier one is not retried as this one.
    if (send.phase === "failed" && send.content !== draftContent()) send = { phase: "idle" };
  }

  function handleChange(change: ChatComposerEditorChange): void {
    draft = change.document;
    draftMarkdown = change.markdown;
    draftReferences = change.references;
    refusal = null;
    saveDraft();
    const end = change.plainText.length;
    updatePicker(change.plainText, editor?.selection() ?? { start: end, end }, change.references);
  }

  /** Puts a picked native emoji in place of the draft selection and keeps the caret after it. */
  function insertEmoji(value: string): void {
    const icon = parseProjectIcon(value);
    if (icon.kind !== "emoji") return;
    const previousText = chatComposerPlainText(draft);
    const next = replaceChatComposerText(draft, selection, icon.emoji);
    draftReferences = rebaseChatMessageReferences(
      previousText,
      chatComposerPlainText(next.document),
      draftReferences,
      selection.start,
      selection.end,
    );
    draft = next.document;
    draftMarkdown = chatComposerMarkdown(next.document);
    selection = { start: next.selection.end, end: next.selection.end };
    editor?.setDocument(draft, draftReferences);
    editor?.focus(selection);
    saveDraft();
  }

  /**
   * Opens, refines, or closes the reference picker for the caret: `#` links channels, tasks, and pages, and `@`
   * mentions either person in the conversation. A direct message offers no agents.
   */
  function updatePicker(
    text: string,
    caret: ChatComposerSelection,
    references: readonly ChatMessageReference[],
  ): void {
    const trigger = closed === null ? chatReferenceTriggerAtCaret(text, caret, references) : null;
    if (!trigger) {
      closePicker();
      return;
    }
    const token = ++pickerToken;
    // While the query is refined, the current results stay until the new ones replace them.
    picker = (picker.phase === "ready" || picker.phase === "loading") && picker.trigger.kind === trigger.kind
      ?{ phase: "loading", trigger, token, entries: picker.entries, index: picker.index }
      : { phase: "loading", trigger, token, entries: [], index: 0 };
    const read = trigger.kind === "mention" ? mentionEntries(trigger.query) : hashEntries(trigger.query);
    read.then(
      (entries) => {
        if (picker.phase !== "loading" || picker.token !== token) return;
        picker = { phase: "ready", trigger, entries, index: firstPickerIndex(entries) };
      },
      (error: unknown) => {
        if (picker.phase !== "loading" || picker.token !== token) return;
        picker = { phase: "failed", trigger, message: chatErrorMessage(error) };
      },
    );
  }

  /** The people of the conversation whose name matches `query`, this person first. */
  async function mentionEntries(query: string): Promise<ReferenceCandidate[]> {
    return personReferenceCandidates(await listChatConversationPeople(target.conversationId), query, {
      group: t("chat.organization.people"),
      description: t("chat.organization.humanMember"),
      selfDescription: t("chat.organization.you"),
      selfName: preferences.profileDisplayName.trim() || t("chat.timeline.you"),
      unknownName: t("chat.timeline.unknownAuthor"),
    });
  }

  /** The channels, tasks, and pages of the project whose name matches `query`. */
  async function hashEntries(query: string): Promise<ReferenceCandidate[]> {
    const currentProjectGroup = t("chat.organization.currentProjectChannels");
    const [channels, items] = await Promise.all([
      listChatNavigationChannels(),
      searchChatReferenceItems(target.projectId, query),
    ]);
    const channelEntries = channelReferenceCandidates(
      channels.filter((channel) => channel.projectId === target.projectId),
      query,
      { currentProjectId: target.projectId, currentProjectGroup, ancestry: channelAncestry },
    );
    const itemEntries = itemReferenceCandidates(items, {
      taskGroup: t("chat.organization.projectTasks"),
      pageGroup: t("chat.organization.projectPages"),
      description: projects.projects.find((entry) => entry.id === target.projectId)?.name ?? "",
    });
    return hashReferenceCandidates(channelEntries, itemEntries, currentProjectGroup);
  }

  /** Reads the picker's query again after a failed read. */
  function retryPicker(): void {
    if (!editor) return;
    updatePicker(editor.plainText(), editor.selection(), editor.messageReferences());
  }

  function closePicker(): void {
    pickerToken += 1;
    picker = { phase: "closed" };
  }

  /** The group and project a channel belongs to, which the picker shows under its name. */
  function channelAncestry(channel: ChatChannelRead): string {
    const project = projects.projects.find((entry) => entry.id === channel.projectId);
    const group = projects.groups.find((entry) => entry.id === project?.groupId);
    return [group?.name, project?.name].filter(Boolean).join(" / ") || channel.projectId;
  }

  /** Puts the chosen channel, task, page, or person in place of the typed query as a reference. */
  function chooseReference(candidate: ReferenceCandidate): void {
    if (picker.phase === "closed" || !editor) return;
    const reference = candidateReference(candidate);
    const { trigger } = picker;
    closePicker();
    if (reference) editor.insertReference(trigger.start, trigger.end, reference);
  }

  /** Closes the picker on a press outside it and outside the composer. */
  function closePickerOutside(event: PointerEvent): void {
    if (picker.phase === "closed" || !(event.target instanceof Node)) return;
    if (pickerRoot?.contains(event.target) || composerRoot?.contains(event.target) || isAppFloatingSurfaceTarget(event.target)) return;
    closePicker();
  }

  /** Moves through or chooses from the open picker; returns whether the key was used. */
  function handlePickerKey(event: KeyboardEvent): boolean {
    if (picker.phase === "closed") return false;
    if (event.key === "Escape") {
      event.preventDefault();
      closePicker();
      return true;
    }
    if (picker.phase !== "ready") return false;
    const { entries, index } = picker;
    let next: number | null = null;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") next = nextPickerIndex(entries, index, event.key === "ArrowDown" ? 1 : -1);
    else if (event.key === "Home") next = firstPickerIndex(entries);
    else if (event.key === "End") next = lastPickerIndex(entries);
    else if ((event.key === "Enter" || event.key === "Tab") && entries[index]) {
      event.preventDefault();
      chooseReference(entries[index]);
      return true;
    }
    if (next === null) return false;
    event.preventDefault();
    picker = { ...picker, index: next };
    return true;
  }

  /** Loads the emoji picker on first use; it then mounts already open. */
  async function openEmojiPicker(): Promise<void> {
    if (EmojiPicker) return;
    try {
      EmojiPicker = (await import("$lib/components/icon-picker/IconPicker.svelte")).default;
    } catch (error: unknown) {
      attachError = chatErrorMessage(error);
    }
  }

  /** Reads the project's primary working folder, which a device without its own bindings imports into. */
  function loadPrimaryFolder(): void {
    const token = ++nextToken;
    primaryFolder = { phase: "loading", token };
    readChatProjectPrimaryWorkingFolder(target.projectId).then(
      (read) => {
        if (primaryFolder.phase !== "loading" || primaryFolder.token !== token) return;
        primaryFolder = { phase: "loaded", folderId: read.workingFolderId };
      },
      (error: unknown) => {
        if (primaryFolder.phase !== "loading" || primaryFolder.token !== token) return;
        primaryFolder = { phase: "failed", message: chatErrorMessage(error, t("chatErrors.actions.fileAction")) };
      },
    );
  }

  /** Adds attachments imported for this conversation, unless the view closed while they were imported. */
  function addAttachments(conversationId: string, imported: readonly ChatAttachmentRead[]): void {
    if (destroyed || conversationId !== target.conversationId || imported.length === 0) return;
    attachments = [...attachments, ...imported];
    saveDraft();
  }

  function removeAttachment(attachmentId: string): void {
    attachments = attachments.filter((attachment) => attachment.id !== attachmentId);
    saveDraft();
  }

  /** The folder to import into, or `null` after saying in place why nothing can be attached. */
  function importFolder(): ProjectWorkingFolderId | null {
    if (closed !== null) return null;
    if (attachFolderId === null) refusal = attachUnavailable;
    return attachFolderId;
  }

  /** Imports images pasted or dropped into the composer. */
  async function importFiles(files: File[]): Promise<void> {
    const folderId = importFolder();
    if (folderId === null) return;
    const invalid = validateImageFiles(files, attachments.length);
    if (invalid) {
      attachError = invalid;
      return;
    }
    const conversationId = target.conversationId;
    attachError = null;
    try {
      const imported = await Promise.all(files.map(async (file) => importChatImage(
        folderId,
        crypto.randomUUID(),
        file.name,
        new Uint8Array(await file.arrayBuffer()),
      )));
      addAttachments(conversationId, imported);
    } catch (error: unknown) {
      attachError = chatErrorMessage(error, t("chatErrors.actions.fileAction"));
    }
  }

  /** Attaches pasted or dropped text too large to read inline as a text attachment. */
  async function importLargeText(text: string): Promise<void> {
    if (closed !== null) return;
    if (attachFolderId === null) {
      attachError = t("chat.composer.paste.attachmentUnavailable");
      return;
    }
    if (attachments.length >= CHAT_IMAGE_LIMIT) {
      attachError = t("chat.composer.paste.attachmentLimit", CHAT_IMAGE_LIMIT);
      return;
    }
    const folderId = attachFolderId;
    const conversationId = target.conversationId;
    attachError = null;
    try {
      const attachment = await importChatTextSnippet(
        folderId,
        crypto.randomUUID(),
        t("chat.composer.paste.snippetName", pastedTextLineCount(text)),
        text,
      );
      addAttachments(conversationId, [attachment]);
    } catch (error: unknown) {
      attachError = chatErrorMessage(error, t("chatErrors.actions.fileAction"));
    }
  }

  function handleImageInput(event: Event & { currentTarget: HTMLInputElement }): void {
    const files = [...(event.currentTarget.files ?? [])];
    event.currentTarget.value = "";
    if (files.length > 0) void importFiles(files);
  }

  /** Opens the system image dialog on desktop, or the file input elsewhere. */
  async function pickImages(): Promise<void> {
    const folderId = importFolder();
    if (folderId === null) return;
    const available = Math.max(0, CHAT_IMAGE_LIMIT - attachments.length);
    if (available === 0) {
      attachError = t("chat.composer.paste.attachmentLimit", CHAT_IMAGE_LIMIT);
      return;
    }
    if (!localExecution) {
      imageInput?.click();
      return;
    }
    const conversationId = target.conversationId;
    attachError = null;
    try {
      const imported = await pickChatImages(
        folderId,
        Array.from({ length: available }, () => crypto.randomUUID()),
        t("chat.composer.attachImages"),
      );
      addAttachments(conversationId, imported);
    } catch (error: unknown) {
      attachError = chatErrorMessage(error, t("chatErrors.actions.fileAction"));
    }
  }

  /** Whether `value` is still ahead; the scheduling helpers load on first use, so an unscheduled send never waits for them. */
  async function scheduleIsFuture(value: string): Promise<boolean> {
    const { chatScheduleIsFuture } = await import("$lib/chat/composer/message-scheduling");
    return chatScheduleIsFuture(value);
  }

  function selectSchedule(nextScheduledFor: string, nextRecurrence: ChatRecurrenceSpec | null): void {
    scheduledFor = nextScheduledFor;
    scheduledRecurrence = nextRecurrence;
    scheduleError = null;
    saveDraft();
  }

  function clearSchedule(): void {
    scheduledFor = null;
    scheduledRecurrence = null;
    scheduleError = null;
    saveDraft();
  }

  /** Puts a document with its links and attachments in the editor, as when an edit starts or ends. */
  function loadEditor(
    document: ChatComposerDocument,
    markdown: string,
    references: readonly ChatMessageReference[],
    nextAttachments: readonly ChatAttachmentRead[],
  ): void {
    closePicker();
    draft = document;
    draftMarkdown = markdown;
    draftReferences = references;
    attachments = nextAttachments;
    editor?.setDocument(document, references);
    editor?.focus();
  }

  /**
   * Loads a scheduled message into the editor with its attachments, time, and repeat rule. A repeating message shows
   * its pending occurrence as the time, so saving without touching the time keeps its series where it is.
   */
  function startScheduledEdit(message: ChatScheduledMessageRead): void {
    if (messageEdit || send.phase === "sending" || message.state === "dispatching") return;
    saveDraft();
    const ids = message.attachmentIds;
    messageEdit = {
      kind: "scheduled",
      phase: ids.length === 0 ? "ready" : "loading",
      message,
      draftScheduledFor: scheduledFor,
      draftRecurrence: scheduledRecurrence,
    };
    const recurrence = message.recurrence;
    scheduledFor = recurrence ? recurrence.nextOccurrenceAt : message.scheduledFor;
    scheduledRecurrence = recurrence
      ? { rule: { ...recurrence.rule }, timeZone: recurrence.timeZone, quietPolicy: recurrence.quietPolicy }
      : null;
    scheduleError = null;
    loadEditor(parseChatComposerDocument(message.richContent, message.normalizedMarkdown), message.normalizedMarkdown, message.references, []);
    if (ids.length > 0) void loadEditedAttachments(message.id, ids);
  }

  /** Reads the attachments of the message being edited; a failed read ends the edit and says why. */
  async function loadEditedAttachments(messageId: string, ids: readonly string[]): Promise<void> {
    try {
      if (attachFolderId === null) throw new Error(attachUnavailable ?? t("chatErrors.actions.fileAction"));
      const reads = await readChatAttachments(attachFolderId, [...ids]);
      if (messageEdit?.phase !== "loading" || editedMessageId(messageEdit) !== messageId) return;
      const byId = new Map(reads.map((read) => [read.id, read]));
      attachments = ids.flatMap((id) => byId.get(id) ?? []);
      messageEdit = { ...messageEdit, phase: "ready" };
    } catch (error: unknown) {
      if (editedMessageId(messageEdit) !== messageId) return;
      endMessageEdit();
      scheduleError = chatErrorMessage(error, t("chatErrors.actions.fileAction"));
    }
  }

  /** Ends a message edit and puts the set aside draft, with its delivery choice, back in the editor. */
  function endMessageEdit(): void {
    const ended = messageEdit;
    if (!ended) return;
    messageEdit = null;
    const saved = chat.directDraft(target.conversationId);
    scheduledFor = ended.draftScheduledFor;
    scheduledRecurrence = ended.draftRecurrence;
    loadEditor(saved?.document ?? chatComposerDocumentFromText(""), saved?.markdown ?? "", saved?.references ?? [], saved?.attachments ?? []);
  }

  function discardMessageEdit(): void {
    if (messageEdit?.phase === "saving") return;
    scheduleError = null;
    endMessageEdit();
  }

  /**
   * Saves the editor over the scheduled message it holds. A message that was sent, cancelled, or started sending
   * meanwhile ends the edit with an explanation and a fresh list.
   */
  async function saveScheduledEdit(): Promise<void> {
    const editing = messageEdit;
    if (editing?.phase !== "ready" || editing.kind !== "scheduled" || closed !== null || !hasContent || tooLarge) return;
    const original = editing.message;
    const when = scheduledFor;
    if (!when) {
      scheduleError = t("chat.organization.invalidScheduleTime");
      return;
    }
    messageEdit = { ...editing, phase: "saving" };
    scheduleError = null;
    try {
      const originalScheduledFor = original.recurrence?.nextOccurrenceAt ?? original.scheduledFor;
      if (when !== originalScheduledFor && !(await scheduleIsFuture(when))) {
        messageEdit = { ...editing, phase: "ready" };
        scheduleError = t("chat.organization.invalidScheduleTime");
        return;
      }
      await chat.updateScheduledOrganizationalMessage({
        scheduledMessageId: original.id,
        scheduledFor: when,
        normalizedMarkdown: draftMarkdown,
        richContent: chatComposerDocumentVersioned(draft),
        attachmentIds: attachments.map((attachment) => attachment.id),
        references: [...draftReferences],
        alsoSendToChannel: false,
        recurrence: scheduledRecurrence,
      });
      endMessageEdit();
      loadScheduled();
    } catch (error: unknown) {
      scheduleError = chatErrorMessage(error, t("chatErrors.actions.scheduleAction"));
      const code = chatErrorCode(error);
      if (code === "not_found" || code === "busy") {
        endMessageEdit();
        loadScheduled();
      } else if (editedMessageId(messageEdit) === original.id) {
        messageEdit = { ...editing, phase: "ready" };
      }
    }
  }

  /** Loads a message this person posted into the editor with its text, links, and attachments; the draft's schedule steps aside. */
  function startPostedEdit(message: ChatMessageRead): void {
    if (messageEdit || send.phase === "sending" || message.deletedAt !== null) return;
    saveDraft();
    const ids = message.attachmentIds;
    messageEdit = {
      kind: "posted",
      phase: ids.length === 0 ? "ready" : "loading",
      message,
      draftScheduledFor: scheduledFor,
      draftRecurrence: scheduledRecurrence,
    };
    scheduledFor = null;
    scheduledRecurrence = null;
    scheduleError = null;
    loadEditor(parseChatComposerDocument(message.richContent, message.normalizedMarkdown), message.normalizedMarkdown, message.references, []);
    if (ids.length > 0) void loadEditedAttachments(message.itemId, ids);
  }

  /** Puts a message the server returned in place of the one shown, as after an edit or delete. */
  function replaceShownMessage(updated: ChatMessageRead): void {
    if (!shown) return;
    shown = { ...shown, messages: shown.messages.map((message) => message.itemId === updated.itemId ? updated : message) };
  }

  /**
   * Saves the editor as a new revision of the posted message it holds. A message that changed or was deleted
   * meanwhile keeps the edit open with an explanation, so the text is not lost.
   */
  async function savePostedEdit(): Promise<void> {
    const editing = messageEdit;
    if (editing?.phase !== "ready" || editing.kind !== "posted" || closed !== null || !hasContent || tooLarge) return;
    const original = editing.message;
    messageEdit = { ...editing, phase: "saving" };
    scheduleError = null;
    try {
      const updated = await editChatMessage({
        itemId: original.itemId,
        expectedRevisionId: original.revisionId,
        normalizedMarkdown: draftMarkdown,
        richContent: chatComposerDocumentVersioned(draft),
        attachmentIds: attachments.map((attachment) => attachment.id),
        references: [...draftReferences],
      });
      replaceShownMessage(updated);
      if (editedMessageId(messageEdit) === original.itemId) endMessageEdit();
      loadLatest();
    } catch (error: unknown) {
      scheduleError = chatErrorMessage(error, t("chatErrors.actions.messageAction"));
      if (editedMessageId(messageEdit) === original.itemId) messageEdit = { ...editing, phase: "ready" };
    }
  }

  /** Shows a failed message action, such as a delete or a Sent from lookup, under the composer. */
  function reportMessageActionError(error: unknown): void {
    scheduleError = chatErrorMessage(error, t("chatErrors.actions.messageAction"));
  }

  /** Adds or removes this person's reaction on a message and shows the message as it now reads. */
  async function togglePostedReaction(message: ChatMessageRead, reaction: string): Promise<void> {
    replaceShownMessage(await toggleChatMessageReaction(message.itemId, reaction));
  }

  /** Deletes a message this person posted after they confirmed it. */
  async function deletePostedMessage(message: ChatMessageRead): Promise<void> {
    replaceShownMessage(await deleteChatMessage(message.itemId));
    loadLatest();
  }

  /** Sends the editor: saves the message being edited, schedules the draft, or posts it at once. */
  async function submit(): Promise<void> {
    // The message includes the last dictated words.
    if (editorRoot && dictation.runsAt(editorRoot)) await dictation.finish();
    if (messageEdit?.kind === "posted") void savePostedEdit();
    else if (messageEdit) void saveScheduledEdit();
    else void post();
  }

  async function post(): Promise<void> {
    if (send.phase === "sending" || closed !== null || !hasContent || tooLarge) return;
    const markdown = draftMarkdown;
    const sent = attachments;
    const references = draftReferences;
    const when = scheduledFor;
    const recurrence = scheduledRecurrence;
    const content = draftContent();
    const commandId = send.phase === "failed" && send.content === content ? send.commandId : crypto.randomUUID();
    send = { phase: "sending", commandId, content };
    scheduleError = null;
    try {
      if (when !== null && !(await scheduleIsFuture(when))) {
        send = { phase: "idle" };
        scheduleError = t("chat.organization.invalidScheduleTime");
        return;
      }
      const message: PostDirectMessageRequest = {
        clientCommandId: commandId,
        conversationId: target.conversationId,
        normalizedMarkdown: markdown,
        richContent: chatComposerDocumentVersioned(draft),
        attachmentIds: sent.map((attachment) => attachment.id),
        references: [...references],
      };
      // A retried schedule reuses the command id as the scheduled message id, so it is stored once.
      if (when === null) await postChatDirectMessage(message);
      else await scheduleChatDirectMessage({ scheduledMessageId: commandId, scheduledFor: when, message, recurrence });
      send = { phase: "idle" };
      if (when !== null && scheduledFor === when) {
        scheduledFor = null;
        scheduledRecurrence = null;
      }
      // Text typed or files attached while the message was on its way are another message, so only what was sent clears.
      if (draftMarkdown === markdown) {
        const empty = chatComposerDocumentFromText("");
        editor?.setDocument(empty);
        draft = empty;
        draftMarkdown = "";
        draftReferences = [];
      }
      attachments = attachments.filter((attachment) => !sent.includes(attachment));
      saveDraft();
      if (when !== null) {
        loadScheduled();
        return;
      }
      loadLatest();
      void scrollToEnd();
    } catch (error: unknown) {
      if (send.phase === "sending" && send.commandId === commandId) {
        send = { phase: "failed", commandId, content, message: chatErrorMessage(error, t("collaboration.privateChat.directSendFailed")) };
      }
    }
  }

  /** Finishes the conversation's setup; a step that stops short keeps the notice and names why. */
  async function finishSetup(): Promise<boolean> {
    if (finish.phase === "running") return false;
    finish = { phase: "running" };
    try {
      const settled = await finishPrivateConversation(target.projectId, target.conversationId);
      finish = settled.stopped === null ? { phase: "idle" } : { phase: "failed", code: settled.stopped };
      refresh();
      loadStanding();
      return settled.stopped === null;
    } catch (error: unknown) {
      finish = { phase: "failed", code: normalizeCollaborationError(error).code };
      return false;
    }
  }

  /** Unblocks the other person, who keeps no contact when they were never one; the composer then returns. */
  async function unblockPartner(): Promise<void> {
    const row = blockedPartner;
    if (row === null || unblockStep.phase === "saving") return;
    unblockStep = { phase: "saving", personKey: row.publicKey };
    try {
      await contacts.unblock({ id: row.id, expectedRevision: row.revision });
      unblockStep = { phase: "idle" };
    } catch (error: unknown) {
      unblockStep = { phase: "failed", personKey: row.publicKey, code: normalizeContactsError(error).code };
    }
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return;
    if (handlePickerKey(event)) return;
    if (editor?.handleKeydown(event)) return;
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void submit();
    }
  }

  function reserveDockSpace(metrics: ChatComposerDockMetrics): void {
    if (metrics.height === dockHeight || !paneShown()) return;
    const followEnd = atEnd();
    dockHeight = metrics.height;
    if (followEnd) void scrollToEnd();
  }

  onMount(() => {
    if (!editorRoot) return;
    editor = new ChatComposerEditor(editorRoot, draft, {
      onChange: handleChange,
      onSelectionChange: (next) => {
        selection = next;
        if (editor) updatePicker(editor.plainText(), next, editor.messageReferences());
      },
    }, draftReferences);
    selection = editor.selection();
    if (focusEditorOnMount && closed === null) editor.focus();
    return () => {
      destroyed = true;
      editor = null;
    };
  });

  $effect(() => {
    void target.conversationId;
    untrack(() => {
      loadLatest();
      loadStanding();
      loadPrimaryFolder();
      loadScheduled();
    });
  });

  $effect(() => {
    void contacts.ensureLoaded().catch((error: unknown) => console.error("Read the people you blocked failed", error));
  });

  /**
   * Blocking the other person ends any edit and closes the composer menus; blocking or unblocking rereads the messages
   * from the newest page, since what they posted after the block shows only while they are not blocked.
   */
  let shownBlocked: boolean | null = null;
  $effect(() => {
    const blocked = blockedPartner !== null;
    const previous = shownBlocked;
    shownBlocked = blocked;
    if (previous === null || previous === blocked) return;
    untrack(() => {
      if (blocked) {
        if (messageEdit && messageEdit.phase !== "saving") endMessageEdit();
        closePicker();
        scheduleMenuOpen = false;
        scheduledMessagesOpen = false;
        scheduleError = null;
      }
      shown = null;
      older = { phase: "idle" };
      loadLatest();
    });
  });

  // A scheduled message sent, cancelled, or dispatched from this window may have posted here or left the list.
  $effect(() => {
    const version = chat.scheduledMessagesVersion;
    if (version === seenScheduledVersion) return;
    seenScheduledVersion = version;
    untrack(() => {
      loadScheduled();
      refresh();
    });
  });

  $effect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    onCollaborationChanged(refreshAll).then(
      (stop) => {
        if (disposed) stop();
        else unlisten = stop;
      },
      (error: unknown) => console.error("Listen for direct conversation changes failed", error),
    );
    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  $effect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    listenSyncApplied((tables) => {
      if (tables.some((table) => CHAT_SYNC_TABLES.includes(table))) refreshAll();
    }).then(
      (stop) => {
        if (disposed) stop();
        else unlisten = stop;
      },
      (error: unknown) => console.error("Listen for synced direct messages failed", error),
    );
    return () => {
      disposed = true;
      unlisten?.();
    };
  });
  /** Marks the shown conversation read when the window regains focus or the reader scrolls to its newest message. */
  function markReadIfSeen(): void {
    const pending = unseen;
    if (pending !== null && pending === target.conversationId) markRead(pending, atEnd());
  }
</script>

<svelte:window onfocus={markReadIfSeen} onpointerdown={closePickerOutside} />

{#snippet finishAction()}
  <button type="button" class="notice-action-text" disabled={finish.phase === "running"} aria-busy={finish.phase === "running"} onclick={() => { void finishSetup(); }}>{#if finish.phase === "running"}<LoaderCircle size={12} class="animate-spin" aria-hidden="true" />{/if}<span>{t("collaboration.privateChat.resume")}</span></button>
{/snippet}

{#snippet unblockAction()}
  <button type="button" class="notice-action-text" disabled={unblockStep.phase === "saving"} aria-busy={unblockStep.phase === "saving"} onclick={() => { void unblockPartner(); }}>{#if unblockStep.phase === "saving"}<LoaderCircle size={12} class="animate-spin" aria-hidden="true" />{/if}<span>{t("chat.organization.unblockPerson")}</span></button>
{/snippet}

<section class="direct-surface"style:--chat-composer-dock-height={`${dockHeight}px`} aria-label={t("collaboration.privateChat.directLabel", target.title)} data-direct-conversation-id={target.conversationId}>
  <div bind:this={feed} data-mobile-scroll-fade class="direct-feed" role="feed" onscroll={markReadIfSeen} aria-busy={latest.phase === "loading"}>
    <div class="feed-canvas">
      {#if latest.phase === "failed"}
        <Notice class="feed-error" message={latest.message} onRetry={loadLatest} />
      {/if}
      {#if older.phase === "failed"}
        <Notice class="feed-error" message={older.message} onRetry={loadOlder} />
      {:else if shown?.previousCursor}
        <button type="button" class="load-older" disabled={older.phase === "loading"} aria-busy={older.phase === "loading"} onclick={loadOlder}>{#if older.phase === "loading"}<LoaderCircle size={12} class="animate-spin" aria-hidden="true" />{/if}<span>{t("chat.organization.loadOlder")}</span></button>
      {/if}
      {#each rows as row (row.id)}
        <div class="feed-row" data-feed-row-id={row.id}>
          {#if row.kind === "date-divider"}
            <div class="divider" class:first-date={row.first}><span>{row.label}</span></div>
          {:else if row.kind === "message"}
            {@const editable = closed === null && isOwnMessage(row.message)}
            <ChatOrganizationalMessage message={row.message} grouped={row.grouped} showReplyStrip={false} actions={closed === "blocked" ? BLOCKED_DIRECT_MESSAGE_TOOLBAR_ACTIONS : editable ? OWN_DIRECT_MESSAGE_TOOLBAR_ACTIONS : DIRECT_MESSAGE_TOOLBAR_ACTIONS} onEdit={editable ? startPostedEdit : undefined} onDelete={editable ? deletePostedMessage : undefined} onToggleReaction={togglePostedReaction} onActionError={reportMessageActionError} />
          {/if}
        </div>
      {/each}
      {#if shown === null && latest.phase === "loading"}
        <Loading layout="fill" />
      {:else if shown !== null && messages.length === 0 && latest.phase !== "failed"}
        <p class="direct-empty">{t("collaboration.privateChat.directEmpty")}</p>
      {/if}
    </div>
  </div>
  <div class="direct-composer-dock" use:chatComposerDock={{ onMeasure: reserveDockSpace, scroller: feed }}>
    {#if partnerLeft}
      <div class="direct-blocked" data-direct-left>
        <Notice role="status" tone="neutral" icon={Lock} message={t("collaboration.privateChat.directPartnerLeft", target.title)} copy={false} />
      </div>
    {:else if blockedPartner !== null}
      <div class="direct-blocked" data-direct-blocked>
        <Notice role="status" tone="neutral" icon={Ban} message={t("collaboration.privateChat.directBlocked", target.title)} copy={false} actions={unblockAction} />
        {#if unblockFailure}<Notice message={unblockFailure} onRetry={unblockPartner} />{/if}
        <!-- Scheduled messages wait here while blocked; they can still be read and cancelled. -->
        <ChatScheduledMessagesSummary bind:open={scheduledMessagesOpen} {scheduledMessages} disabled held onMessagesChange={(next) => { scheduledMessages = next; }} onError={(message) => { scheduleError = message; }} />
        {#if scheduleError}<Notice message={scheduleError} copy={false} />{/if}
      </div>
    {/if}
    <!-- The composer stays mounted while replaced, so its editor and draft return with an unblock. -->
    <div bind:this={composerRoot} class="direct-composer" hidden={composerReplaced}>
      {#if messageEdit}
        <ChatScheduledEditBar label={messageEdit.kind === "posted" ? t("chat.organization.editingPostedMessage") : undefined} discardDisabled={messageEdit.phase === "saving"} saveDisabled={messageEdit.phase !== "ready" || closed !== null || !hasContent} onDiscard={discardMessageEdit} onSave={submit} />
      {:else if !composerReplaced}
        <ChatScheduledMessagesSummary bind:open={scheduledMessagesOpen} {scheduledMessages} disabled={closed !== null} onMessagesChange={(next) => { scheduledMessages = next; }} onEdit={closed === null ? startScheduledEdit : undefined} onOpen={() => { scheduleMenuOpen = false; }} onError={(message) => { scheduleError = message; }} />
      {/if}
      {#if closedMessage}
        <ChatComposerNotice role="status" icon={Lock} message={closedMessage} copy={false} actions={canFinish ? finishAction : undefined} />
        {#if finish.phase === "failed"}<ChatComposerNotice title={t("collaboration.privateChat.actionFailed")} message={t(`collaboration.share.error.${finish.code}`)} onRetry={finishSetup} retryLabel={t("collaboration.privateChat.retry")} />{/if}
      {/if}
      {#if tooLarge}<ChatComposerNotice message={t("chat.organization.messageTooLarge")} copy={false} />{/if}
      {#if refusal}<ChatComposerNotice role="status" message={refusal} copy={false} onDismiss={() => { refusal = null; }} />{/if}
      {#if attachError}<ChatComposerNotice message={attachError} copy={false} onDismiss={() => { attachError = null; }} />{/if}
      {#if primaryFolder.phase === "failed"}<ChatComposerNotice message={primaryFolder.message} onRetry={loadPrimaryFolder} />{/if}
      {#if send.phase === "failed"}<ChatComposerNotice message={send.message} onRetry={post} />{/if}
      {#if scheduleError && !composerReplaced}<ChatComposerNotice message={scheduleError} copy={false} onDismiss={() => { scheduleError = null; }} />{/if}
      {#if textNotice}<ChatComposerNotice {...textNotice} copy={false} onDismiss={() => { textNotice = null; }} />{/if}
      <ChatComposerFrame
        bind:editorRoot
        bind:textNotice
        editor={() => editor ?? undefined}
        disabled={closed !== null}
        label={placeholder}
        {placeholder}
        showMeter={false}
        role="combobox"
        menuOpen={picker.phase !== "closed"}
        menuId="chat-direct-reference-picker"
        activeOptionId={picker.phase === "ready" && picker.entries.length > 0 ? `chat-direct-reference-${picker.index}` : undefined}
        onKeydown={handleKeydown}
        onFiles={(files) => { void importFiles(files); }}
        onLargeText={(text) => { void importLargeText(text); }}
      >
        {#snippet menu()}
          {#if picker.phase !== "closed"}
          <ChatReferencePickerMenu
            bind:element={pickerRoot}
            composer={composerRoot}
            id="chat-direct-reference-picker"
            optionIdPrefix="chat-direct-reference-"
            label={picker.trigger.kind === "mention" ? t("chat.organization.people") : t("chat.organization.referenceChannel")}
            entries={picker.phase === "ready" || picker.phase === "loading" ? picker.entries : []}
            selectedIndex={picker.phase === "ready" ? picker.index : -1}
            loading={picker.phase === "loading" && picker.entries.length === 0}
            error={picker.phase === "failed" ? picker.message : null}
            onRetry={retryPicker}
            onHighlight={(index) => { if (picker.phase === "ready") picker = { ...picker, index }; }}
            onChoose={chooseReference}
          />
          {/if}
        {/snippet}
        {#snippet above()}
          {#if attachments.length > 0}
            <div class="context-chips">
              {#each attachments as attachment, index (attachment.id)}
                {@const chip = chipNames[index]}
                {@const chipLabel = chip.kind === "text_snippet" ? chip.name : t("chat.organization.imageNumber", chip.number)}
                <button type="button" aria-label={t("chat.composer.removeAttachment", chipLabel)} onclick={() => removeAttachment(attachment.id)}>{#if chip.kind === "text_snippet"}<FileText size={12} />{:else}<Image size={12} />{/if}<span class="chip-label">{chipLabel}</span><span aria-hidden="true">×</span></button>
              {/each}
            </div>
          {/if}
        {/snippet}
        {#snippet leading()}
          <button type="button" class="tool-button" disabled={closed !== null || primaryFolder.phase === "loading"} aria-disabled={attachFolderId === null} aria-label={t("chat.composer.attachImages")} title={attachUnavailable ?? t("chat.composer.attachImages")} onclick={() => void pickImages()}><Plus size={16} /></button>
          {#if !localExecution}<input bind:this={imageInput} type="file" accept={CHAT_IMAGE_CONTENT_TYPES.join(",")} multiple class="hidden" tabindex="-1" aria-hidden="true" onchange={handleImageInput} />{/if}
          {#if EmojiPicker}
            <EmojiPicker value="none" onChange={insertEmoji} ariaLabel={t("chat.composer.insertEmoji")} showIcons={false} showUpload={false} showRemove={false} showCustomEmoji={false} panelAlign="start" initiallyOpen>
              {#snippet trigger({ open, toggle, panelId })}
                <button type="button" class="tool-button" class:active={open} aria-label={t("chat.composer.insertEmoji")} aria-haspopup="dialog" aria-expanded={open} aria-controls={panelId} disabled={closed !== null} title={t("chat.composer.insertEmoji")} onclick={toggle}><Smile size={15} /></button>
              {/snippet}
            </EmojiPicker>
          {:else}
            <button type="button" class="tool-button" aria-label={t("chat.composer.insertEmoji")} aria-haspopup="dialog" aria-expanded="false" disabled={closed !== null} title={t("chat.composer.insertEmoji")} onclick={() => void openEmojiPicker()}><Smile size={15} /></button>
          {/if}
          <ChatScheduleMenuAnchor bind:open={scheduleMenuOpen} {scheduledFor} recurrence={scheduledRecurrence} allowClear={messageEdit === null} disabled={busy || messageEdit?.kind === "posted"} onSelect={selectSchedule} onClear={clearSchedule} onOpen={() => { scheduledMessagesOpen = false; }} onError={(message) => { scheduleError = message; }}>
            {#snippet trigger({ preload, toggle })}
              <button type="button" class="tool-button" class:active={scheduleMenuOpen || scheduledFor !== null} aria-label={scheduleLabel} aria-haspopup="dialog" aria-expanded={scheduleMenuOpen} aria-pressed={scheduledFor !== null} disabled={closed !== null} title={scheduleLabel} onpointerenter={preload} onfocus={preload} onclick={toggle}><Clock3 size={15} /></button>
            {/snippet}
          </ChatScheduleMenuAnchor>
        {/snippet}
        {#snippet actions()}
          <button type="button" class="send-button" data-action={messageEdit ? "save" : "send"} disabled={busy || closed !== null || !hasContent || messageEdit?.phase === "loading"} aria-disabled={tooLarge} aria-busy={busy} aria-label={sendLabel} data-app-tooltip={t("chat.composer.sendTooltip", "Enter")} onclick={submit}>{#if busy}<LoaderCircle size={16} class="animate-spin" />{:else}<ArrowUp size={16} />{/if}</button>
        {/snippet}
      </ChatComposerFrame>
    </div>
  </div>
</section>

<style>
  .direct-surface { position:relative; display:flex; min-height:0; flex:1; flex-direction:column; overflow:hidden; }
  .direct-feed { min-height:0; flex:1; overflow-y:scroll; overscroll-behavior:contain; }
  .feed-canvas { --channel-feed-section-space:1.2rem; --chat-message-row-padding-inline:0rem; width:min(calc(100% - var(--chat-conversation-gutter,1rem) - var(--chat-conversation-gutter,1rem)),var(--chat-conversation-max-width,60rem)); min-height:100%; margin-inline:auto; padding-bottom:calc(var(--chat-composer-dock-height,0px) + 1rem); }
  .feed-row { display:flow-root; }
  .divider { display:flex; align-items:center; gap:0.5rem; margin:0.75rem 0; color:var(--muted-foreground); font-size:calc(0.65rem * var(--type-scale)); }
  .divider.first-date { margin-top:var(--channel-feed-section-space); margin-bottom:calc(var(--channel-feed-section-space) - var(--chat-conversation-entry-space,0.45rem)); }
  .divider::before,.divider::after { height:1px; flex:1; background:var(--border); content:""; }
  .load-older { display:flex; width:fit-content; align-items:center; gap:0.3rem; margin:0.6rem auto; border-radius:0.4rem; padding:0.3rem 0.55rem; color:var(--muted-foreground); font-size:calc(0.7rem * var(--type-scale)); }.load-older:hover:not(:disabled) { background:var(--accent); }.load-older:disabled { opacity:0.6; }
  .direct-empty { padding:2rem 1rem; color:var(--muted-foreground); font-size:var(--panel-detail-font-size); text-align:center; }
  .feed-canvas > :global(.feed-error) { width:fit-content; max-width:100%; margin-inline:auto; padding:1rem; font-size:calc(0.78rem * var(--type-scale)); }
  /* The dock floats over the feed end like a channel's, and only the composer takes pointer input. */
  .direct-composer-dock { position:absolute; inset:auto 0 0; z-index:1; display:flex; justify-content:center; padding:0.5rem var(--chat-conversation-gutter,1rem) 0.75rem; background:linear-gradient(to bottom,transparent var(--chat-composer-dock-backdrop-top,0px),var(--cal-bg) var(--chat-composer-dock-backdrop-top,0px)); pointer-events:none; }
  .direct-composer { --composer-button-size:1.9rem; --composer-send-visual-size:2.35rem; --composer-control-size:var(--composer-button-size); width:min(100%,var(--chat-conversation-max-width,60rem)); }
  .direct-composer > :global(*) { pointer-events:auto; }
  .direct-blocked { display:grid; gap:0.25rem; width:min(100%,var(--chat-conversation-max-width,60rem)); padding:0.5rem; font-size:calc(0.75rem * var(--type-scale)); pointer-events:auto; }
  .context-chips { display:flex; flex-wrap:wrap; gap:0.3rem; padding:0.65rem 0.5rem 0; }.context-chips button { display:flex; max-width:14rem; align-items:center; gap:0.25rem; border-radius:999px; background:var(--accent); padding:0.22rem 0.45rem; font-size:calc(0.68rem * var(--type-scale)); }.context-chips button span { color:var(--muted-foreground); }.context-chips .chip-label { overflow:hidden; color:inherit; text-overflow:ellipsis; white-space:nowrap; }
  .tool-button { display:grid; width:var(--composer-button-size); height:var(--composer-button-size); place-items:center; border-radius:0.5rem; color:var(--muted-foreground); }.tool-button:hover:not(:disabled),.tool-button.active { background:var(--accent); color:var(--foreground); }.tool-button:disabled,.tool-button[aria-disabled="true"] { opacity:0.45; }
  .send-button { display:grid; width:var(--composer-button-size); height:var(--composer-button-size); flex:0 0 auto; place-items:center; border-radius:999px; background:color-mix(in srgb,var(--primary) 92%,transparent); color:var(--primary-foreground); box-shadow:0 2px 7px color-mix(in srgb,var(--primary) 22%,transparent); }.send-button:disabled,.send-button[aria-disabled="true"] { opacity:0.45; }
  @media (pointer:coarse) { .tool-button,.send-button { min-width:2.75rem; min-height:2.75rem; } }
  @container chat-shell (max-width:440px) { .direct-surface { --chat-conversation-gutter:0.5rem; } }
</style>
