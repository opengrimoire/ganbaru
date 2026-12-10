<script lang="ts">
  import MessageCircle from "@lucide/svelte/icons/message-circle";
  import type { ChatMessageRead, ChatMessageReference, ChatParticipantRead } from "$lib/chat/contracts";
  import { DEFAULT_MESSAGE_TOOLBAR_ACTIONS, organizationalMessageActionTarget, type ChatMessageToolbarAction, type ChatOwnMessageActions } from "$lib/chat/timeline/message-action-target";
  import { getAllContexts, mount, unmount, untrack } from "svelte";
  import { openChatExternalUrl } from "$lib/api/chat";
  import { ORGANIZATIONAL_REFERENCE_SLOT_ATTRIBUTE, renderOrganizationalMarkdown, type RenderedOrganizationalMarkdown } from "$lib/chat/timeline/organizational-markdown";
  import { inlineReferenceView, isOwnMessage, isTruncatedChatMessage, organizationalMessageAuthor } from "$lib/chat/timeline/organizational-message-model";
  import { chatAgentUpdatePresentation, chatFailureTechnicalDetail, type ChatAgentFailureCause } from "$lib/chat/timeline/agent-update";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import Notice from "$lib/components/ui/Notice.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { formatDateTime } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChatPaneEvents } from "$lib/chat/pane-events";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getNavigation } from "$lib/stores/navigation.svelte";
  import { openPlaceInTab } from "$lib/stores/place-opener";
  import { notesPageProjectId } from "$lib/notes/project-membership";
  import { getWorkspacePaneScope } from "$lib/workspace-tabs/pane-scope";
  import { useProjects } from "$lib/stores/projects.svelte";
  import ChatIdentityButton from "$lib/components/chat/identity/ChatIdentityButton.svelte";
  import ChatPersonIdentityButton from "$lib/components/chat/identity/ChatPersonIdentityButton.svelte";
  import { authorPersonCardSubject, mentionPersonCardSubject } from "$lib/chat/timeline/person-card";
  import { listChatConversationPeople } from "$lib/api/chat";
  import { localChatParticipant } from "$lib/chat/agents/local-participant.svelte";
  import ChatMessageActionToolbar from "./ChatMessageActionToolbar.svelte";
  import ChatMessageReactionList from "./ChatMessageReactionList.svelte";
  import { heldMessageActionsKey, messageTouchActions } from "./message-touch-actions.svelte";
  import ChatParticipantAvatar from "$lib/components/chat/identity/ChatParticipantAvatar.svelte";
  import ChatSharedAuthorAvatar from "$lib/components/chat/identity/ChatSharedAuthorAvatar.svelte";
  import "./chat-markdown.css";

  let {
    message,
    grouped = false,
    showReplyStrip = true,
    actions = DEFAULT_MESSAGE_TOOLBAR_ACTIONS,
    currentResponseSettings = false,
    onOpenThread = () => undefined,
    onActionError,
    answerChoices = [],
    onChooseAnswer,
    onRetryFailure,
    onEdit,
    onDelete,
    onToggleReaction,
  }: {
    message: ChatMessageRead;
    grouped?: boolean;
    showReplyStrip?: boolean;
    /** The message toolbar's actions in order; reactions show only when it offers them, and an empty list hides the toolbar. */
    actions?: readonly ChatMessageToolbarAction[];
    currentResponseSettings?: boolean;
    onOpenThread?: (trigger: HTMLElement) => void;
    /** Shows a failed message action, such as a Sent from lookup, in the surrounding view. */
    onActionError?: (error: unknown) => void;
    /** Suggested answers offered as chips, for a question that still waits for an answer. */
    answerChoices?: readonly string[];
    /** Puts the chosen answer in the composer. */
    onChooseAnswer?: (choice: string) => void;
    /** Retries the failed work, offered on the failure message that still stands for it. */
    onRetryFailure?: () => unknown;
    /** Loads a message the local person wrote into the composer; without it the message offers no Edit. */
    onEdit?: (message: ChatMessageRead) => void;
    /** Deletes a message the local person wrote once they confirm; without it the message offers no Delete. */
    onDelete?: (message: ChatMessageRead) => Promise<unknown>;
    /** Saves the local person's reaction toggle; without it the message uses the selected channel's Chat store. */
    onToggleReaction?: (message: ChatMessageRead, reaction: string) => Promise<unknown>;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const chat = useChat();
  const paneEvents = useChatPaneEvents();
  const preferences = getPreferences();
  const navigation = getNavigation();
  /** The workspace pane this message renders in, so a linked page opens in the matching Notes workspace. */
  const paneScope = getWorkspacePaneScope();
  const projects = useProjects();
  const touchActionsKey = $props.id();
  let actionToolbarVisible = $state(false);
  const authorView = $derived(organizationalMessageAuthor(message, {
    localProfileDisplayName: preferences.profileDisplayName,
    you: t("chat.timeline.you"),
    unknownAuthor: t("chat.timeline.unknownAuthor"),
  }));
  const authorDisplayName = $derived(authorView.name);
  /** The local participant row to open from the author, kept only where the row is not a writer claim. */
  const authorParticipant = $derived(
    message.sharedAuthor ? (authorView.kind === "self" && message.author?.kind === "local_user" ? message.author : null) : message.author,
  );
  /** The card of an author who is another person or their published agent. */
  const authorCardSubject = $derived(authorPersonCardSubject(authorView));
  const authorLeft = $derived((authorView.kind === "person" || authorView.kind === "published_agent") && authorView.left);
  const authorOwnerLabel = $derived(
    authorView.kind === "published_agent"
      ? (authorView.ownerName ? t("chat.timeline.agentOf", authorView.ownerName) : t("chat.timeline.agentOfUnknown"))
      : null,
  );
  const actionTarget = $derived(organizationalMessageActionTarget(message));
  const deleted = $derived(message.deletedAt !== null);
  /** Edit and Delete, offered only on a live message the local person wrote; agents and system rows never qualify. */
  const ownMessageActions = $derived.by((): ChatOwnMessageActions | null => {
    if (deleted || !onEdit || !onDelete || !isOwnMessage(message)) return null;
    const edit = onEdit;
    return { onEdit: () => edit(message), onDelete: () => { confirmingDelete = true; } };
  });
  const reactable = $derived(actions.includes("reaction") && !deleted);

  /** Adds or removes the local person's reaction, reporting a failure to the surrounding view. */
  async function toggleReaction(reaction: string): Promise<void> {
    try {
      if (onToggleReaction) await onToggleReaction(message, reaction);
      else await chat.toggleOrganizationalMessageReaction(message.itemId, reaction);
    } catch (error: unknown) {
      onActionError?.(error);
    }
  }

  let confirmingDelete = $state(false);
  let deleting = $state(false);

  /** Deletes the message after the person confirmed, reporting a failure to the surrounding view. */
  async function confirmDelete(): Promise<void> {
    confirmingDelete = false;
    if (!onDelete || deleting) return;
    deleting = true;
    try {
      await onDelete(message);
    } catch (error: unknown) {
      onActionError?.(error);
    } finally {
      deleting = false;
    }
  }
  const agentUpdate = $derived(chatAgentUpdatePresentation(message.richContent));
  const failure = $derived(agentUpdate?.kind === "failure" ? agentUpdate : null);
  const contexts = getAllContexts();

  /** The localized explanation of a failure; the stored provider text is only reachable through copy. */
  function failureMessage(cause: ChatAgentFailureCause): string {
    switch (cause.kind) {
      case "error": return chatErrorMessage({ code: cause.code });
      case "provider_limit": return t("chat.composer.providerLimitUntimed");
      case "launch":
      case "unknown": return t("chatErrors.generic");
    }
  }

  /** The lead-in naming the agent and whether it failed before or after output. */
  function failureTitle(cause: ChatAgentFailureCause): string {
    return cause.kind === "launch"
      ? t("chat.runs.outcome.failedBeforeOutput", authorDisplayName)
      : t("chat.runs.outcome.failedAfterOutput", authorDisplayName);
  }
  let copy: HTMLDivElement | undefined = $state();
  let previousRender: { key: string; value: RenderedOrganizationalMarkdown } | undefined;
  /** Reuses the previous render while the text and references are unchanged, so a refresh keeps mounted references. */
  const renderedCopy = $derived.by(() => {
    const key = JSON.stringify([message.normalizedMarkdown, message.references]);
    if (previousRender?.key === key) return previousRender.value;
    const value = renderOrganizationalMarkdown(message.normalizedMarkdown, message.references);
    previousRender = { key, value };
    return value;
  });
  const truncated = $derived(isTruncatedChatMessage(message));

  function participantForReference(reference: Extract<ChatMessageReference, { kind: "participant" }>): ChatParticipantRead {
    const current = [
      ...(chat.selectedChannel?.memberships ?? []).map((membership) => membership.participant),
      ...chat.agentIdentities.map((agent) => agent.participant),
      ...(message.replyThread?.participants ?? []),
      ...(message.author ? [message.author] : []),
    ].find((participant) => participant.id === reference.participantId);
    return current ?? {
      id: reference.participantId,
      kind: reference.participantKind,
      displayName: reference.metadata.labelSnapshot,
      avatar: { schemaVersion: 1, value: {} },
      revision: 0,
      archivedAt: null,
    };
  }

  /** Whether a mention names another person, who has no participant row on this device to open. */
  function isOtherPersonMention(
    reference: Extract<ChatMessageReference, { kind: "participant" }>,
    mentionsYou: boolean,
  ): boolean {
    return !mentionsYou && reference.participantKind === "human" && reference.participantId.startsWith("person:");
  }

  function openReference(reference: ChatMessageReference): void {
    if (reference.kind === "channel") {
      void chat.selectChannel(reference.channelId);
      return;
    }
    if (reference.kind === "workingFolder") {
      chat.selectWorkingFolder(reference.workingFolderId);
      return;
    }
    if (reference.kind === "workspacePath") {
      paneEvents.dispatchEvent(new CustomEvent("ganbaru:chat-open-file", {
        detail: {
          workingFolderId: reference.workingFolderId,
          relativePath: reference.relativePath,
        },
      }));
      return;
    }
    if (reference.kind === "task") {
      void openTask(reference.taskId).catch((error: unknown) => onActionError?.(error));
      return;
    }
    if (reference.kind === "notesPage") {
      void openPage(reference.pageId).catch((error: unknown) => onActionError?.(error));
      return;
    }
    if (reference.kind === "executionEnvironment") {
      chat.setExecutionEnvironment(reference.executionEnvironmentId);
    }
  }

  /** Opens the linked task in Projects, with its detail open. */
  async function openTask(taskId: string): Promise<void> {
    const projectId = projects.taskById(taskId)?.projectId
      ?? (await import("$lib/api/projects").then((api) => api.loadProjectTaskDetail(taskId))).task.projectId;
    await projects.openTask(projectId, taskId);
    navigation.navigate("projects");
  }

  /** Opens the linked page inside its project's Notes view, or in Notes when it has no project this pane knows of. */
  async function openPage(pageId: string): Promise<void> {
    // Notes loads on first use so the Chat bundle does not carry the Notes workspace.
    const { getNotesWorkspace } = await import("$lib/stores/notes.svelte");
    const workspace = getNotesWorkspace(paneScope);
    const page = workspace.allPages.find((candidate) => candidate.id === pageId);
    const projectId = page ? notesPageProjectId(page) : null;
    if (projectId !== null) {
      openPlaceInTab({ kind: "notes", projectId, item: { type: "notes-page", id: pageId } });
      return;
    }
    await workspace.selectPage(pageId, { openMode: "full" });
    navigation.navigate("notes");
  }

  $effect(() => {
    const root = copy;
    const { slots } = renderedCopy;
    // A renamed or missing target remounts the references with its current title.
    void message.referenceTargets;
    if (!root) return;
    const mounted: ReturnType<typeof mount>[] = [];
    const filled: HTMLElement[] = [];
    untrack(() => {
      for (const slot of slots) {
        const target = root.querySelector(`[${ORGANIZATIONAL_REFERENCE_SLOT_ATTRIBUTE}="${slot.index}"]`);
        if (!(target instanceof HTMLElement)) continue;
        target.replaceChildren();
        filled.push(target);
        const reference = slot.reference;
        if (reference.kind === "participant") {
          // A mention of the local person stands out, as a mention notifies them.
          const mentionsYou = localChatParticipant.isLocal(reference.participantId);
          target.classList.toggle("mentions-you", mentionsYou);
          if (isOtherPersonMention(reference, mentionsYou)) {
            const { participantId } = reference;
            const conversationId = message.conversationId;
            mounted.push(mount(ChatPersonIdentityButton, {
              target,
              context: contexts,
              props: {
                subject: mentionPersonCardSubject(participantId, slot.text, null),
                loadSubject: async () => mentionPersonCardSubject(
                  participantId,
                  slot.text,
                  await listChatConversationPeople(conversationId),
                ),
                presentation: "mention",
                triggerLabel: slot.text,
              },
            }));
            continue;
          }
          mounted.push(mount(ChatIdentityButton, {
            target,
            context: contexts,
            props: {
              get participant() { return participantForReference(reference); },
              presentation: "mention",
              // A mention of yourself shows your current display name, whatever name it was posted with.
              triggerLabel: reference.participantKind === "local_user" ? null : slot.text,
              get currentResponseSettings() { return currentResponseSettings; },
            },
          }));
        } else {
          target.append(referenceControl(reference, slot.text));
        }
      }
    });
    return () => {
      for (const component of mounted) void unmount(component);
      for (const target of filled) target.replaceChildren();
    };
  });

  $effect(() => {
    const root = copy;
    if (!root) return;
    root.addEventListener("click", openExternalLink);
    return () => root.removeEventListener("click", openExternalLink);
  });

  /**
   * Builds the inline control for a channel, task, page, working folder, path, or environment reference, or a plain label for a
   * reference whose target is not on this device.
   */
  function referenceControl(reference: ChatMessageReference, postedText: string): HTMLElement {
    const view = inlineReferenceView(reference, postedText, message.referenceTargets);
    if (!view.available) {
      const label = document.createElement("span");
      label.className = "inline-reference unavailable";
      label.textContent = view.text;
      label.title = t("chat.organization.referenceUnavailable");
      return label;
    }
    const button = document.createElement("button");
    button.type = "button";
    button.className = "inline-reference";
    button.textContent = view.text;
    button.addEventListener("click", () => openReference(reference));
    return button;
  }

  function openExternalLink(event: MouseEvent): void {
    const link = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>("a[data-chat-external-link]") : null;
    if (!link) return;
    event.preventDefault();
    void openChatExternalUrl(link.href).catch((error: unknown) => onActionError?.(error));
  }

</script>

<article
  class="message-row"
  class:grouped
  data-message-item-id={message.itemId}
  tabindex="-1"
  aria-label={`${authorDisplayName}, ${formatDateTime(localization.locale, Date.parse(message.createdAt), { dateStyle: "medium", timeStyle: "short" })}`}
  use:messageTouchActions={touchActionsKey}
  data-message-touch-actions
  onpointerenter={(event) => { if (event.pointerType !== "touch") actionToolbarVisible = true; }}
  onpointerleave={() => { actionToolbarVisible = false; }}
  onfocusin={(event) => { if (event.target instanceof Element && event.target.matches(":focus-visible")) actionToolbarVisible = true; }}
  onfocusout={(event) => {
    if (!(event.relatedTarget instanceof Node) || !event.currentTarget.contains(event.relatedTarget)) {
      actionToolbarVisible = false;
    }
  }}
>
  <div class="avatar-cell">
    {#if !grouped && authorParticipant}<ChatIdentityButton participant={authorParticipant} presentation="avatar" size={34} {currentResponseSettings} />{:else if !grouped && authorCardSubject}<ChatPersonIdentityButton subject={authorCardSubject} presentation="avatar" size={34} />{:else if !grouped && message.sharedAuthor}<ChatSharedAuthorAvatar author={authorView} size={34} />{/if}
  </div>
  <div class="message-body">
    {#if !grouped}
      <header>
        <strong>{#if authorParticipant}<ChatIdentityButton participant={authorParticipant} presentation="name" triggerLabel={authorDisplayName} {currentResponseSettings} />{:else if authorCardSubject}<ChatPersonIdentityButton subject={authorCardSubject} presentation="name" />{:else}{authorDisplayName}{/if}</strong>
        {#if authorOwnerLabel}<span class="author-note">{authorOwnerLabel}</span>{/if}
        {#if authorLeft}<span class="author-note author-left" title={t("chat.timeline.authorLeftDetail")}>{t("chat.timeline.authorLeft")}<span class="sr-only">, {t("chat.timeline.authorLeftDetail")}</span></span>{/if}
        <time datetime={message.createdAt}>{formatDateTime(localization.locale, Date.parse(message.createdAt), { timeStyle: "short" })}</time>
      </header>
    {/if}
    {#if deleted}
      <p class="message-deleted" data-message-deleted>{t("chat.organization.messageDeleted")}</p>
    {:else if failure}
      <div class="message-failure" data-chat-failure>
        <Notice
          title={failureTitle(failure.cause)}
          message={failureMessage(failure.cause)}
          copy={chatFailureTechnicalDetail(failure.code, message.normalizedMarkdown) ?? false}
          onRetry={onRetryFailure}
          retryLabel={onRetryFailure ? t("chat.organization.retry") : undefined}
          role="status"
        />
      </div>
    {:else}
      <div bind:this={copy} class="message-copy chat-markdown" data-selectable-content>{@html renderedCopy.html}</div>
      {#if message.editedAt}<span class="edited-marker" data-message-edited title={formatDateTime(localization.locale, Date.parse(message.editedAt), { dateStyle: "medium", timeStyle: "short" })}>{t("chat.organization.edited")}</span>{/if}
    {/if}
    {#if truncated}<p class="message-elision">{t("chat.organization.truncatedMessage")}</p>{/if}
    {#if message.attachmentIds.length > 0}
      <div class="message-context">
        {#if message.attachmentIds.length > 0}<span>{t("chat.organization.images", message.attachmentIds.length)}</span>{/if}
      </div>
    {/if}
    {#if agentUpdate?.kind === "delegation_outcome"}
      <div class="message-context" data-delegation-outcome><span>{t(`chat.delegation.states.${agentUpdate.state}`)}</span></div>
    {/if}
    {#if agentUpdate?.kind === "schedule_proposal"}
      {@const proposal = agentUpdate.proposal}
      {#await import("./ChatScheduleProposalCard.svelte") then module}
        <module.default proposalItemId={message.itemId} {proposal} />
      {/await}
    {/if}
    {#if agentUpdate?.kind === "push_request"}
      {@const push = agentUpdate.push}
      {#await import("./ChatPushRequestCard.svelte") then module}
        <module.default requestItemId={message.itemId} {push} />
      {/await}
    {/if}
    {#if agentUpdate?.kind === "note_proposal"}
      {#await import("./ChatNoteProposalCard.svelte") then module}
        <module.default proposalItemId={message.itemId} body={message.normalizedMarkdown} />
      {/await}
    {/if}
    {#if onChooseAnswer && answerChoices.length > 0}
      <div class="answer-choices" role="group" aria-label={t("chat.questions.choices")} data-answer-choices>
        {#each answerChoices as choice (choice)}
          <button type="button" class="answer-choice" aria-label={t("chat.questions.useChoice", choice)} onclick={() => onChooseAnswer(choice)}>{choice}</button>
        {/each}
      </div>
    {/if}
    {#if showReplyStrip && message.replyThread}
      <button type="button" class="reply-strip" data-reply-thread-id={message.replyThread.id} onclick={(event) => onOpenThread(event.currentTarget)}>
        <span class="reply-avatars">
          {#each message.replyThread.participants.slice(0, 3) as participant (participant.id)}<ChatParticipantAvatar {participant} size={20} shape="compact" />{/each}
        </span>
        <MessageCircle size={13} />
        <span>{t("chat.organization.replies", message.replyThread.replyCount)}</span>
        {#if message.replyThread.unread}<span class="unread-dot" aria-label={t("chat.status.unread")}></span>{/if}
        {#if message.replyThread.unseenFailure}<span class="unread-dot failure-dot" role="img" aria-label={t("chat.channels.unseenFailure")} data-chat-thread-failure></span>{/if}
      </button>
    {/if}
    {#if reactable}<ChatMessageReactionList reactions={message.reactions} onToggle={(reaction) => void toggleReaction(reaction)} />{/if}
    {#if actions.length > 0 && !deleted}
      <ChatMessageActionToolbar
        target={actionTarget}
        {actions}
        {ownMessageActions}
        onReact={reactable ? (reaction) => void toggleReaction(reaction) : undefined}
        visible={actionToolbarVisible || heldMessageActionsKey() === touchActionsKey}
        placement={grouped ? "grouped-message" : "participant-header"}
        onError={onActionError}
      />
    {/if}
  </div>
</article>

{#if confirmingDelete}
  <ConfirmDialog
    title={t("chat.organization.deleteMessageTitle")}
    message={t("chat.organization.deleteMessageImpact")}
    confirmLabel={t("chat.organization.deleteMessage")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => { void confirmDelete(); }}
    onCancel={() => { confirmingDelete = false; }}
  />
{/if}

<style>
  .message-row { display:grid; grid-template-columns:34px minmax(0,1fr); gap:0.65rem; padding:var(--chat-conversation-entry-space,0.45rem) var(--chat-message-row-padding-inline,1rem); outline:none; }
  .message-row:focus-visible { border-radius:0.45rem; outline:2px solid var(--ring); outline-offset:-2px; }
  .message-row.grouped { padding-top:0.08rem; }
  .avatar-cell { min-height:1px; }
  .message-body { --chat-message-action-anchor-bottom:1.3rem; --chat-message-reaction-margin-top:0.35rem; position:relative; min-width:0; }
  .message-row:not(.grouped) .message-body { transform:translateY(-4px); }
  header { display:flex; min-height:1.3rem; flex-wrap:wrap; align-items:baseline; gap:0 0.4rem; min-width:0; }
  .author-note { color:var(--muted-foreground); font-size:var(--chat-organizational-time-font-size,calc(0.6875rem * var(--type-scale))); overflow-wrap:anywhere; }
  .author-left { padding:0 0.3rem; border-radius:999px; background:var(--muted); }
  header strong { font-size:var(--chat-organizational-font-size,calc(0.875rem * var(--type-scale))); } header time { color:var(--muted-foreground); font-size:var(--chat-organizational-time-font-size,calc(0.6875rem * var(--type-scale))); }
  .message-copy { overflow-wrap:anywhere; color:var(--foreground); font-size:var(--chat-organizational-font-size,calc(0.875rem * var(--type-scale))); line-height:var(--chat-organizational-line-height,calc(1.3125rem * var(--type-scale))); }
  .message-copy :global(.inline-reference) { display:inline; border-radius:0.25rem; background:color-mix(in srgb,var(--primary) 10%,transparent); padding-inline:0.1rem; color:color-mix(in srgb,var(--primary) 76%,var(--foreground)); font:inherit; }
  .message-copy :global(.inline-reference:hover),.message-copy :global(.inline-reference:focus-visible) { text-decoration:underline; }
  .message-copy :global(.inline-reference.unavailable) { background:var(--accent); color:var(--muted-foreground); text-decoration:line-through; }
  .message-copy :global([data-chat-reference-slot].mentions-you) { border-radius:0.25rem; background:color-mix(in srgb,var(--primary) 18%,transparent); }
  .message-failure { font-size:var(--chat-organizational-font-size,calc(0.875rem * var(--type-scale))); }
  .message-failure :global(.notice) { line-height:var(--chat-organizational-line-height,calc(1.3125rem * var(--type-scale))); }
  .message-deleted { color:var(--muted-foreground); font-size:var(--chat-organizational-font-size,calc(0.875rem * var(--type-scale))); font-style:italic; line-height:var(--chat-organizational-line-height,calc(1.3125rem * var(--type-scale))); }
  .edited-marker { color:var(--muted-foreground); font-size:var(--chat-organizational-time-font-size,calc(0.6875rem * var(--type-scale))); }
  .message-elision { margin-top:0.2rem; color:var(--muted-foreground); font-size:var(--chat-organizational-time-font-size,calc(0.6875rem * var(--type-scale))); font-style:italic; }
  .message-context { display:flex; flex-wrap:wrap; gap:0.3rem; margin-top:0.3rem; }
  .message-context span { border-radius:999px; background:var(--accent); padding:0.15rem 0.4rem; color:var(--muted-foreground); font-size: calc(0.65rem * var(--type-scale)); }
  .reply-strip { display:flex; width:100%; min-height:2rem; align-items:center; gap:0.4rem; margin-top:0.35rem; border-radius:0.4rem; color:color-mix(in srgb,var(--primary) 70%,var(--foreground)); font-size: calc(0.68rem * var(--type-scale)); text-align:left; }
  .reply-strip:hover,.reply-strip:focus-visible { background:color-mix(in srgb,var(--accent) 45%,transparent); }
  .reply-avatars { display:flex; align-items:center; gap:0.25rem; padding-left:0.2rem; }
  .unread-dot { width:0.42rem; height:0.42rem; flex:0 0 auto; border-radius:999px; background:var(--primary); }
  .failure-dot { background:var(--destructive); }
  .answer-choices { display:flex; flex-wrap:wrap; gap:0.3rem; margin-top:0.4rem; }
  .answer-choice { min-height:1.75rem; max-width:100%; overflow:hidden; border:1px solid var(--border); border-radius:999px; padding:0.15rem 0.6rem; color:var(--foreground); font-size: calc(0.72rem * var(--type-scale)); text-overflow:ellipsis; white-space:nowrap; }
  .answer-choice:hover,.answer-choice:focus-visible { background:var(--accent); }
  @media (pointer:coarse) { .answer-choice { min-height:2.75rem; } }
</style>
