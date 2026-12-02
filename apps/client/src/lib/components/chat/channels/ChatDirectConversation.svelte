<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import FileText from "@lucide/svelte/icons/file-text";
  import Image from "@lucide/svelte/icons/image";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Lock from "@lucide/svelte/icons/lock";
  import Plus from "@lucide/svelte/icons/plus";
  import Smile from "@lucide/svelte/icons/smile";
  import {
    importChatImage,
    importChatTextSnippet,
    pickChatImages,
    postChatDirectMessage,
    readChatDirectConversationPage,
    readChatProjectPrimaryWorkingFolder,
    setChatDirectConversationRead,
  } from "$lib/api/chat";
  import {
    finishPrivateConversation,
    listPrivateConversations,
    normalizeCollaborationError,
    onCollaborationChanged,
    type CollaborationErrorCode,
  } from "$lib/api/collaboration";
  import { listenSyncApplied } from "$lib/api/sync";
  import type { ChatAttachmentRead, ChatDirectPosting, ProjectWorkingFolderId } from "$lib/chat/contracts";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { composerAttachmentChipNames, projectAttachmentFolderId } from "$lib/chat/composer/composer-attachments";
  import { CHAT_IMAGE_CONTENT_TYPES, CHAT_IMAGE_LIMIT, validateImageFiles } from "$lib/chat/composer/model";
  import { pastedTextLineCount } from "$lib/chat/composer/paste";
  import { DIRECT_MESSAGE_TOOLBAR_ACTIONS } from "$lib/chat/timeline/message-action-target";
  import { parseProjectIcon } from "$lib/projects/icons/values";
  import { ChatComposerEditor, type ChatComposerEditorChange } from "$lib/chat/composer/editor";
  import {
    chatComposerDocumentFromText,
    chatComposerDocumentVersioned,
    chatComposerMarkdown,
    chatComposerPlainText,
    chatMessageTooLarge,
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
  import { CHAT_SYNC_TABLES } from "$lib/chat/sync-presentation";
  import { buildChannelFeedRows } from "$lib/chat/timeline/channel-feed-rows";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChat, type ChatDirectConversationTarget } from "$lib/stores/chat.svelte";
  import ChatComposerFrame from "$lib/components/chat/composer/ChatComposerFrame.svelte";
  import { chatComposerDock, type ChatComposerDockMetrics } from "$lib/components/chat/composer/composer-dock";
  import ChatOrganizationalMessage from "$lib/components/chat/timeline/ChatOrganizationalMessage.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";

  let { target }: { target: ChatDirectConversationTarget } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const chat = useChat();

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
  /** Why the composer is closed, said in its place: the setup is unfinished, or this person may only read. */
  type Closed = "only_this_device" | "setting_up" | "not_added" | "read_only" | "unavailable";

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
  let attachments = $state.raw<readonly ChatAttachmentRead[]>(savedDraft?.attachments ?? []);
  let primaryFolder = $state.raw<PrimaryFolderRead>({ phase: "loading", token: 0 });
  let attachError = $state<string | null>(null);
  /** The editor selection, kept while focus is in the emoji picker so a picked emoji lands where the caret was. */
  let selection: ChatComposerSelection = { start: 0, end: 0 };
  let EmojiPicker = $state<typeof import("$lib/components/icon-picker/IconPicker.svelte").default | null>(null);
  /** The system image picker used where there is no native file dialog. */
  let imageInput = $state<HTMLInputElement | null>(null);
  let destroyed = false;
  let refusal = $state<string | null>(null);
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
  const placeholder = $derived(t("collaboration.privateChat.directPlaceholder", target.title));
  /** What the composer says in its place, from the newest page's posting and the Private section's standing. */
  const closed = $derived.by((): Closed | null => {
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
      case null: return null;
    }
  });
  const canFinish = $derived(
    target.standing?.canFinish === true && (closed === "only_this_device" || closed === "not_added"),
  );

  function atEnd(): boolean {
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
    if (directReadWait({ focused: document.hasFocus(), latestInView }) !== "none") {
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

  function refreshAll(): void {
    refresh();
    loadStanding();
  }

  /** Names the draft by its text and attachments, so a retry reuses a command id only for the same message. */
  function draftContent(): string {
    return JSON.stringify([draftMarkdown, attachments.map((attachment) => attachment.id)]);
  }

  function saveDraft(): void {
    chat.saveDirectDraft(target.conversationId, { document: draft, markdown: draftMarkdown, attachments });
    // An edited draft is another message, so a failed post of the earlier one is not retried as this one.
    if (send.phase === "failed" && send.content !== draftContent()) send = { phase: "idle" };
  }

  function handleChange(change: ChatComposerEditorChange): void {
    draft = change.document;
    draftMarkdown = change.markdown;
    refusal = null;
    saveDraft();
  }

  /** Puts a picked native emoji in place of the draft selection and keeps the caret after it. */
  function insertEmoji(value: string): void {
    const icon = parseProjectIcon(value);
    if (icon.kind !== "emoji") return;
    const next = replaceChatComposerText(draft, selection, icon.emoji);
    draft = next.document;
    draftMarkdown = chatComposerMarkdown(next.document);
    selection = { start: next.selection.end, end: next.selection.end };
    editor?.setDocument(draft);
    editor?.focus(selection);
    saveDraft();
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

  async function post(): Promise<void> {
    if (send.phase === "sending" || closed !== null || !hasContent || tooLarge) return;
    const markdown = draftMarkdown;
    const sent = attachments;
    const content = draftContent();
    const commandId = send.phase === "failed" && send.content === content ? send.commandId : crypto.randomUUID();
    send = { phase: "sending", commandId, content };
    try {
      await postChatDirectMessage({
        clientCommandId: commandId,
        conversationId: target.conversationId,
        normalizedMarkdown: markdown,
        richContent: chatComposerDocumentVersioned(draft),
        attachmentIds: sent.map((attachment) => attachment.id),
      });
      send = { phase: "idle" };
      // Text typed or files attached while the message was on its way are another message, so only what was sent clears.
      if (draftMarkdown === markdown) {
        const empty = chatComposerDocumentFromText("");
        editor?.setDocument(empty);
        draft = empty;
        draftMarkdown = "";
      }
      attachments = attachments.filter((attachment) => !sent.includes(attachment));
      saveDraft();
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

  function handleKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return;
    if (editor?.handleKeydown(event)) return;
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void post();
    }
  }

  function reserveDockSpace(metrics: ChatComposerDockMetrics): void {
    if (metrics.height === dockHeight) return;
    const followEnd = atEnd();
    dockHeight = metrics.height;
    if (followEnd) void scrollToEnd();
  }

  onMount(() => {
    if (!editorRoot) return;
    editor = new ChatComposerEditor(editorRoot, draft, {
      onChange: handleChange,
      onSelectionChange: (next) => { selection = next; },
    });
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

<svelte:window onfocus={markReadIfSeen} />

{#snippet finishAction()}
  <button type="button" class="notice-action-text" disabled={finish.phase === "running"} aria-busy={finish.phase === "running"} onclick={() => { void finishSetup(); }}>{#if finish.phase === "running"}<LoaderCircle size={12} class="animate-spin" aria-hidden="true" />{/if}<span>{t("collaboration.privateChat.resume")}</span></button>
{/snippet}

<section class="direct-surface" style:--chat-composer-dock-height={`${dockHeight}px`} aria-label={t("collaboration.privateChat.directLabel", target.title)} data-direct-conversation-id={target.conversationId}>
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
            <ChatOrganizationalMessage message={row.message} grouped={row.grouped} showReplyStrip={false} actions={DIRECT_MESSAGE_TOOLBAR_ACTIONS} />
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
    <div class="direct-composer">
      <ChatComposerFrame
        bind:editorRoot
        editor={() => editor ?? undefined}
        disabled={closed !== null}
        label={placeholder}
        {placeholder}
        showMeter={false}
        onKeydown={handleKeydown}
        onFiles={(files) => { void importFiles(files); }}
        onLargeText={(text) => { void importLargeText(text); }}
      >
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
        {/snippet}
        {#snippet actions()}
          <button type="button" class="send-button" disabled={send.phase === "sending" || closed !== null || !hasContent} aria-disabled={tooLarge} aria-busy={send.phase === "sending"} aria-label={send.phase === "sending" ? t("collaboration.privateChat.sending") : t("chat.composer.send")} data-app-tooltip={t("chat.composer.sendTooltip", "Enter")} onclick={() => { void post(); }}>{#if send.phase === "sending"}<LoaderCircle size={16} class="animate-spin" />{:else}<ArrowUp size={16} />{/if}</button>
        {/snippet}
        {#snippet below()}
          {#if closedMessage}
            <Notice class="composer-error" role="status" tone="neutral" icon={Lock} message={closedMessage} copy={false} actions={canFinish ? finishAction : undefined} />
            {#if finish.phase === "failed"}<Notice class="composer-error" title={t("collaboration.privateChat.actionFailed")} message={t(`collaboration.share.error.${finish.code}`)} onRetry={finishSetup} retryLabel={t("collaboration.privateChat.retry")} />{/if}
          {/if}
          {#if tooLarge}<Notice class="composer-error" message={t("chat.organization.messageTooLarge")} copy={false} />{/if}
          {#if refusal}<Notice class="composer-error" role="status" tone="neutral" message={refusal} copy={false} />{/if}
          {#if attachError}<Notice class="composer-error" message={attachError} copy={false} />{/if}
          {#if primaryFolder.phase === "failed"}<Notice class="composer-error" message={primaryFolder.message} onRetry={loadPrimaryFolder} />{/if}
          {#if send.phase === "failed"}<Notice class="composer-error" message={send.message} onRetry={post} />{/if}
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
  .direct-composer { --composer-button-size:1.9rem; --composer-send-visual-size:2.35rem; --composer-control-size:var(--composer-button-size); width:min(100%,var(--chat-conversation-max-width,60rem)); pointer-events:auto; }
  .direct-composer :global(.composer-error) { padding:0 0.5rem 0.5rem; font-size:calc(0.7rem * var(--type-scale)); }
  .context-chips { display:flex; flex-wrap:wrap; gap:0.3rem; padding:0.65rem 0.5rem 0; }.context-chips button { display:flex; max-width:14rem; align-items:center; gap:0.25rem; border-radius:999px; background:var(--accent); padding:0.22rem 0.45rem; font-size:calc(0.68rem * var(--type-scale)); }.context-chips button span { color:var(--muted-foreground); }.context-chips .chip-label { overflow:hidden; color:inherit; text-overflow:ellipsis; white-space:nowrap; }
  .tool-button { display:grid; width:var(--composer-button-size); height:var(--composer-button-size); place-items:center; border-radius:0.5rem; color:var(--muted-foreground); }.tool-button:hover:not(:disabled),.tool-button.active { background:var(--accent); color:var(--foreground); }.tool-button:disabled,.tool-button[aria-disabled="true"] { opacity:0.45; }
  .send-button { display:grid; width:var(--composer-button-size); height:var(--composer-button-size); flex:0 0 auto; place-items:center; border-radius:999px; background:color-mix(in srgb,var(--primary) 92%,transparent); color:var(--primary-foreground); box-shadow:0 2px 7px color-mix(in srgb,var(--primary) 22%,transparent); }.send-button:disabled,.send-button[aria-disabled="true"] { opacity:0.45; }
  @media (pointer:coarse) { .tool-button,.send-button { min-width:2.75rem; min-height:2.75rem; } }
  @container chat-shell (max-width:440px) { .direct-surface { --chat-conversation-gutter:0.5rem; } }
</style>
