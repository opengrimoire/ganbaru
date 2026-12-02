<script lang="ts">
  import MessageCircle from "@lucide/svelte/icons/message-circle";
  import {
    listPrivateConversations,
    normalizeCollaborationError,
    openDirectConversation,
    type CollaborationErrorCode,
  } from "$lib/api/collaboration";
  import {
    canOfferDirectMessage,
    differingPublishedName,
    personCardAvatar,
    type ChatPersonCardSubject,
  } from "$lib/chat/timeline/person-card";
  import { addedFullName } from "$lib/contacts/names";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import ChatIdentityPopover, { type IdentityPresentation } from "./ChatIdentityPopover.svelte";
  import ChatSharedAuthorAvatar from "./ChatSharedAuthorAvatar.svelte";

  /** The direct message action of a card, keyed by the project and person it was offered for. */
  type DirectMessageAction =
    | { phase: "hidden" }
    | { phase: "available"; projectId: string; personKey: string; name: string }
    | { phase: "opening"; projectId: string; personKey: string; name: string }
    | { phase: "failed"; projectId: string; personKey: string; name: string; code: CollaborationErrorCode };

  /**
   * The identity card of another person or another person's published agent in a shared conversation, opened the same
   * way as the local identity card.
   */
  let {
    subject,
    loadSubject,
    presentation,
    triggerLabel = null,
    size = 34,
  }: {
    subject: ChatPersonCardSubject;
    /** Reads a fuller subject when the card starts to open, such as a mention's current standing. */
    loadSubject?: () => Promise<ChatPersonCardSubject>;
    presentation: IdentityPresentation;
    /** Text a name or mention trigger shows, the subject's name when `null`. */
    triggerLabel?: string | null;
    size?: number;
  } = $props();

  const { t } = getLocalization();
  const chat = useChat();
  const contacts = getContacts();
  let open = $state(false);
  let previewPending = $state(false);
  let loadedSubject = $state<ChatPersonCardSubject | null>(null);
  let subjectRequest = 0;
  let action = $state<DirectMessageAction>({ phase: "hidden" });
  let actionRequest = 0;

  const shown = $derived(loadedSubject ?? subject);
  const wanted = $derived(open || previewPending);
  const visibleTriggerLabel = $derived(triggerLabel
    ?? (presentation === "mention" ? `@${shown.name}` : shown.name));
  const goesBy = $derived(shown.kind === "person" ? differingPublishedName(shown.name, shown.publishedName) : null);
  /**
   * The full name the space shares, else the one the person's contact card shares, such as for a partner whose space
   * row predates it.
   */
  const fullName = $derived(shown.kind === "person" ? addedFullName([shown.name, goesBy], shown.fullName ?? contactFullName(shown.personKey)) : null);
  const projectId = $derived(chat.directConversation ? null : chat.selectedChannel?.projectId ?? null);

  function contactFullName(personKey: string | null): string | null {
    if (!personKey) return null;
    return contacts.activeContacts.find((contact) => contact.publicKey === personKey)?.fullName ?? null;
  }

  $effect(() => {
    if (!wanted || !loadSubject) return;
    const request = ++subjectRequest;
    loadSubject()
      .then((read) => { if (request === subjectRequest) loadedSubject = read; })
      // The card keeps the name the trigger already shows when a fuller read fails.
      .catch(() => undefined);
  });

  $effect(() => {
    if (open) void contacts.ensureLoaded().catch(() => undefined);
  });

  $effect(() => {
    const target = shown;
    const owner = projectId;
    const request = ++actionRequest;
    action = { phase: "hidden" };
    if (!open || !owner || target.kind !== "person" || !target.personKey) return;
    if (!canOfferDirectMessage(target, chat.directConversation !== null)) return;
    const personKey = target.personKey;
    listPrivateConversations(owner)
      .then((read) => {
        if (request !== actionRequest || !read.projectShared || read.block !== null) return;
        action = { phase: "available", projectId: owner, personKey, name: target.name };
      })
      // A project this device cannot read private conversations for offers no direct message.
      .catch(() => undefined);
  });

  function standingLabel(): string | null {
    if (shown.kind === "published_agent") return shown.left ? t("chat.organization.personLeft") : null;
    switch (shown.standing) {
      case "member": return null;
      case "left": return t("chat.organization.personLeft");
      case "absent": return t("chat.organization.personAbsent");
      case "unknown": return null;
    }
  }

  /** Opens or creates the direct conversation with the person, then closes the card with `close`. */
  async function messagePerson(close: () => void): Promise<void> {
    if (action.phase !== "available" && action.phase !== "failed") return;
    const target = { projectId: action.projectId, personKey: action.personKey, name: action.name };
    const request = actionRequest;
    action = { phase: "opening", ...target };
    try {
      const settled = await openDirectConversation(target.projectId, target.personKey);
      if (request !== actionRequest) return;
      action = { phase: "available", ...target };
      close();
      chat.openDirectConversation({
        conversationId: settled.conversationId,
        projectId: target.projectId,
        title: target.name,
        standing: { state: settled.state, partnerAdmitted: settled.notAdded.length === 0, canFinish: false },
      });
    } catch (error: unknown) {
      if (request === actionRequest) action = { phase: "failed", ...target, code: normalizeCollaborationError(error).code };
    }
  }
</script>

<ChatIdentityPopover
  {presentation}
  triggerAriaLabel={presentation === "avatar" ? t("chat.organization.identityDetailsFor", visibleTriggerLabel) : undefined}
  cardLabel={t("chat.organization.identityDetailsFor", shown.name)}
  bind:open
  bind:previewPending
>
  {#snippet trigger()}
    {#if presentation === "avatar"}<ChatSharedAuthorAvatar author={personCardAvatar(subject)} {size} />
    {:else}{visibleTriggerLabel}{/if}
  {/snippet}
  {#snippet card(close)}
    <div class="identity-header">
      <ChatSharedAuthorAvatar author={personCardAvatar(shown)} size={40} />
      <div class="identity-heading">
        <div class="identity-name-line"><strong>{shown.name}</strong></div>
        {#if fullName}<small>{fullName}</small>{/if}
        {#if goesBy}<small>{t("chat.organization.personGoesBy", goesBy)}</small>{/if}
        {#if shown.kind === "published_agent"}
          <small>{shown.ownerName ? t("chat.timeline.agentOf", shown.ownerName) : t("chat.timeline.agentOfUnknown")}</small>
        {/if}
      </div>
    </div>

    <div class="identity-body">
      {#if shown.kind === "published_agent"}
        <p class="identity-description">{t("chat.organization.publishedAgentIdentity")}</p>
      {/if}
      {#if standingLabel()}<p class="identity-description">{standingLabel()}</p>{/if}
      {#if action.phase === "failed"}
        <p class="identity-description person-card-error" role="alert">{t(`collaboration.share.error.${action.code}`)}</p>
      {/if}
    </div>

    {#if action.phase !== "hidden"}
      <footer>
        <button type="button" disabled={action.phase === "opening"} aria-busy={action.phase === "opening" || undefined} onclick={() => void messagePerson(close)}>
          <MessageCircle size={13} />{action.phase === "failed" ? t("common.retry") : t("chat.organization.messagePerson")}
        </button>
      </footer>
    {/if}
  {/snippet}
</ChatIdentityPopover>

<style>
  .person-card-error { color: var(--destructive); }
</style>
