<script lang="ts">
  import Ban from "@lucide/svelte/icons/ban";
  import MessageCircle from "@lucide/svelte/icons/message-circle";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import {
    listPrivateConversations,
    normalizeCollaborationError,
    openDirectConversation,
    startDirectConversation,
    type CollaborationErrorCode,
  } from "$lib/api/collaboration";
  import { directStartWaiting, startsOnEnrolledDesktop } from "$lib/chat/private-conversations";
  import {
    canOfferDirectMessage,
    differingPublishedName,
    personBlockOffer,
    personCardAvatar,
    personContactOffer,
    type ChatPersonCardSubject,
  } from "$lib/chat/timeline/person-card";
  import { normalizeContactsError, type ContactsErrorCode, type ContactTrustChoice } from "$lib/api/contacts";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { addedFullName } from "$lib/contacts/names";
  import { contactsMutationErrorKey, describeContactSendError } from "$lib/contacts/presentation";
  import { trustKindForDuration } from "$lib/contacts/trust";
  import { isolateText } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import ChatIdentityPopover, { type IdentityPresentation } from "./ChatIdentityPopover.svelte";
  import ChatSharedAuthorAvatar from "./ChatSharedAuthorAvatar.svelte";

  /**
   * Who a direct message goes to, and whether one of the person's enrolled computers starts the conversation because
   * this device cannot found it.
   */
  type DirectMessageTarget = { projectId: string; personKey: string; name: string; viaEnrolledDesktop: boolean };

  /** The direct message action of a card, keyed by the project and person it was offered for. */
  type DirectMessageAction =
    | { phase: "hidden" }
    | ({ phase: "available" } & DirectMessageTarget)
    | ({ phase: "opening" } & DirectMessageTarget)
    | ({ phase: "requested" } & DirectMessageTarget)
    | ({ phase: "failed"; code: CollaborationErrorCode } & DirectMessageTarget);

  /** Blocking or unblocking the card's person, keyed by the person it acts on so a failure shows on their card only. */
  type BlockStep =
    | { phase: "idle" }
    | { phase: "confirming"; personKey: string; name: string }
    | { phase: "saving"; personKey: string }
    | { phase: "failed"; personKey: string; code: ContactsErrorCode };

  /** A contact request action of the card, keyed by the person it acts on so a failure shows on their card only. */
  type ContactStep =
    | { phase: "idle" }
    | { phase: "saving"; personKey: string }
    | { phase: "failed"; personKey: string; code: ContactsErrorCode; sending: boolean };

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
  let blockStep = $state.raw<BlockStep>({ phase: "idle" });
  let contactStep = $state.raw<ContactStep>({ phase: "idle" });
  const preferences = getPreferences();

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
  const blockedKeys = $derived(new Set(contacts.blocked.map((contact) => contact.publicKey)));
  const blockOffer = $derived(personBlockOffer(shown, blockedKeys));
  const blockFailure = $derived(
    blockStep.phase === "failed" && shown.kind === "person" && shown.personKey === blockStep.personKey
      ? t(`contacts.list.error.${contactsMutationErrorKey(blockStep.code)}`)
      : null,
  );
  const contactOffer = $derived(contacts.loaded
    ? personContactOffer(shown, {
      contactKeys: new Set(contacts.activeContacts.map((contact) => contact.publicKey)),
      blockedKeys,
      pendingRequests: contacts.requests,
    })
    : null);
  const contactSaving = $derived(contactStep.phase === "saving");
  const contactFailure = $derived(
    contactStep.phase === "failed" && shown.kind === "person" && shown.personKey === contactStep.personKey
      ? describeContactFailure(contactStep.code, contactStep.sending)
      : null,
  );

  /**
   * Why a contact request action failed. A missing card means the person publishes none in a space the user shares,
   * such as before their profile reached it.
   */
  function describeContactFailure(code: ContactsErrorCode, sending: boolean): string {
    if (!sending) return t(`contacts.list.error.${contactsMutationErrorKey(code)}`);
    return code === "invalid_card" ? t("chat.organization.contactCardMissing") : describeContactSendError(t, code);
  }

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
    if (!canOfferDirectMessage(target, chat.directConversation !== null, blockedKeys)) return;
    const personKey = target.personKey;
    listPrivateConversations(owner)
      .then((read) => {
        if (request !== actionRequest || !read.projectShared || read.block !== null) return;
        action = { phase: directStartWaiting(read, personKey) ? "requested" : "available", projectId: owner, personKey, name: target.name, viaEnrolledDesktop: startsOnEnrolledDesktop(read) };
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

  /** Closes the card with `close` and asks to confirm blocking its person. */
  function askToBlock(close: () => void): void {
    if (shown.kind !== "person" || shown.personKey === null) return;
    blockStep = { phase: "confirming", personKey: shown.personKey, name: shown.name };
    close();
  }

  /**
   * Blocks the confirmed person. A direct conversation with them stays open and turns blocked in place. A failure
   * reopens the card with the reason.
   */
  async function confirmBlock(): Promise<void> {
    if (blockStep.phase !== "confirming") return;
    const personKey = blockStep.personKey;
    blockStep = { phase: "saving", personKey };
    try {
      await contacts.block(personKey);
      blockStep = { phase: "idle" };
    } catch (error: unknown) {
      blockStep = { phase: "failed", personKey, code: normalizeContactsError(error).code };
      open = true;
    }
  }

  /** Unblocks the card's person, who keeps no contact when they were never one. */
  async function unblock(): Promise<void> {
    if (shown.kind !== "person" || shown.personKey === null) return;
    const personKey = shown.personKey;
    const row = contacts.blocked.find((contact) => contact.publicKey === personKey);
    if (!row) return;
    blockStep = { phase: "saving", personKey };
    try {
      await contacts.unblock({ id: row.id, expectedRevision: row.revision });
      blockStep = { phase: "idle" };
    } catch (error: unknown) {
      blockStep = { phase: "failed", personKey, code: normalizeContactsError(error).code };
    }
  }

  /**
   * Runs a contact request action for `personKey`, the person the card showed when it started, with `sending` set when
   * it sends a new request; a failure shows on that person's card.
   */
  async function runContactStep(personKey: string, sending: boolean, run: () => Promise<void>): Promise<void> {
    contactStep = { phase: "saving", personKey };
    try {
      await run();
      contactStep = { phase: "idle" };
    } catch (error: unknown) {
      contactStep = { phase: "failed", personKey, code: normalizeContactsError(error).code, sending };
    }
  }

  /** The trust a request sent or accepted from a card grants, from the user's contact defaults. */
  function defaultTrust(): ContactTrustChoice {
    return {
      inviteTrust: trustKindForDuration(preferences.contactsInviteTrustDefault),
      messageTrust: trustKindForDuration(preferences.contactsMessageTrustDefault),
    };
  }

  /** Sends, cancels, accepts, or declines the contact request the card offers. */
  function actOnContact(choice: "add" | "cancel" | "accept" | "decline"): void {
    const offer = contactOffer;
    if (offer === null) return;
    if (offer.kind === "add" && choice === "add") {
      void runContactStep(offer.personKey, true, () => contacts.sendMemberRequest(offer.personKey, defaultTrust()));
      return;
    }
    if (offer.kind === "add") return;
    const row = { id: offer.request.id, expectedRevision: offer.request.revision };
    const personKey = offer.request.publicKey;
    if (offer.kind === "sent" && choice === "cancel") void runContactStep(personKey, false, () => contacts.cancel(row));
    if (offer.kind === "received" && choice === "accept") void runContactStep(personKey, false, () => contacts.accept(row, defaultTrust()));
    if (offer.kind === "received" && choice === "decline") void runContactStep(personKey, false, () => contacts.decline(row));
  }

  /**
   * Opens or creates the direct conversation with the person, then closes the card with `close`. Where an enrolled
   * computer starts it instead, the card stays open and says so until the conversation arrives.
   */
  async function messagePerson(close: () => void): Promise<void> {
    if (action.phase !== "available" && action.phase !== "failed") return;
    const target: DirectMessageTarget = {
      projectId: action.projectId,
      personKey: action.personKey,
      name: action.name,
      viaEnrolledDesktop: action.viaEnrolledDesktop,
    };
    const request = actionRequest;
    action = { phase: "opening", ...target };
    try {
      if (target.viaEnrolledDesktop) {
        const answer = await startDirectConversation(target.projectId, target.personKey);
        if (request !== actionRequest) return;
        if (answer.kind === "starting") {
          action = { phase: "requested", ...target };
          return;
        }
        action = { phase: "available", ...target };
        close();
        chat.openDirectConversation({
          conversationId: answer.conversationId,
          projectId: target.projectId,
          title: target.name,
          standing: { state: "active", partnerAdmitted: true, canFinish: false, partnerLeft: false, partnerKey: target.personKey },
        });
        return;
      }
      const settled = await openDirectConversation(target.projectId, target.personKey);
      if (request !== actionRequest) return;
      action = { phase: "available", ...target };
      close();
      chat.openDirectConversation({
        conversationId: settled.conversationId,
        projectId: target.projectId,
        title: target.name,
        standing: { state: settled.state, partnerAdmitted: settled.notAdded.length === 0, canFinish: false, partnerLeft: false, partnerKey: target.personKey },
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
      {#if action.phase === "requested"}
        <p class="identity-description" role="status">{t("collaboration.privateChat.startRequested")}</p>
      {/if}
      {#if action.phase === "failed"}
        <p class="identity-description person-card-error" role="alert">{t(`collaboration.share.error.${action.code}`)}</p>
      {/if}
      {#if blockFailure}<p class="identity-description person-card-error" role="alert">{blockFailure}</p>{/if}
      {#if contactOffer?.kind === "sent"}
        <p class="identity-description" role="status">{t("chat.organization.contactRequestSent")}</p>
      {:else if contactOffer?.kind === "received"}
        <p class="identity-description">{t("chat.organization.contactRequestReceived")}</p>
      {/if}
      {#if contactFailure}<p class="identity-description person-card-error" role="alert">{contactFailure}</p>{/if}
    </div>

    {#if action.phase !== "hidden" || blockOffer !== null || contactOffer !== null}
      <footer>
        {#if contactOffer?.kind === "add"}
          <button type="button" disabled={contactSaving} aria-busy={contactSaving || undefined} onclick={() => actOnContact("add")}>
            <UserPlus size={13} />{t("chat.organization.addContact")}
          </button>
        {:else if contactOffer?.kind === "sent"}
          <button type="button" disabled={contactSaving} aria-busy={contactSaving || undefined} onclick={() => actOnContact("cancel")}>
            {t("chat.organization.cancelContactRequest")}
          </button>
        {:else if contactOffer?.kind === "received"}
          <button type="button" disabled={contactSaving} aria-busy={contactSaving || undefined} onclick={() => actOnContact("accept")}>
            <UserPlus size={13} />{t("contacts.invitations.accept")}
          </button>
          <button type="button" disabled={contactSaving} onclick={() => actOnContact("decline")}>
            {t("contacts.invitations.decline")}
          </button>
        {/if}
        {#if action.phase !== "hidden"}
          <button type="button" disabled={action.phase === "opening" || action.phase === "requested"} aria-busy={action.phase === "opening" || undefined} onclick={() => void messagePerson(close)}>
            <MessageCircle size={13} />{action.phase === "failed" ? t("common.retry") : t("chat.organization.messagePerson")}
          </button>
        {/if}
        {#if blockOffer !== null}
          <button
            type="button"
            disabled={blockStep.phase === "saving"}
            aria-busy={blockStep.phase === "saving" || undefined}
            onclick={() => (blockOffer === "block" ? askToBlock(close) : void unblock())}
          >
            <Ban size={13} />{blockOffer === "block" ? t("chat.organization.blockPerson") : t("chat.organization.unblockPerson")}
          </button>
        {/if}
      </footer>
    {/if}
  {/snippet}
</ChatIdentityPopover>{#if blockStep.phase === "confirming"}
  {@const target = blockStep}
  <ConfirmDialog
    title={t("contacts.list.blockTitle")}
    message={t("chat.organization.blockPersonMessage", isolateText(target.name))}
    confirmLabel={t("chat.organization.blockPerson")}
    cancelLabel={t("contacts.invite.cancel")}
    onConfirm={() => void confirmBlock()}
    onCancel={() => { blockStep = { phase: "idle" }; }}
  />
{/if}

<style>
  .person-card-error { color: var(--destructive); }
</style>
