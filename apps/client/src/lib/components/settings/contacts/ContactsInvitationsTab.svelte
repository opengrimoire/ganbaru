<script lang="ts">
  import { onMount, tick } from "svelte";
  import Inbox from "@lucide/svelte/icons/inbox";
  import Send from "@lucide/svelte/icons/send";
  import { listLeaveBlockers, type ChannelSuccessor, type SoleAdminChannel, type TransferOffer } from "$lib/api/collaboration";
  import LeaveSuccessorsDialog from "$lib/components/invitations/LeaveSuccessorsDialog.svelte";
  import ContactsEmptyState from "$lib/components/contacts/ContactsEmptyState.svelte";
  import ContactsHeadingAction from "$lib/components/contacts/ContactsHeadingAction.svelte";
  import ContactsMailboxSetup from "./ContactsMailboxSetup.svelte";
  import { prepareInvitationsTab } from "./prepare-invitations";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import ApprovalRow from "$lib/components/invitations/ApprovalRow.svelte";
  import InvitationRowView from "$lib/components/invitations/InvitationRowView.svelte";
  import RedeemCodeDialog from "$lib/components/invitations/RedeemCodeDialog.svelte";
  import { sameActionTarget, type InboxAction } from "$lib/components/invitations/inbox-flow";
  import { buildInvitationSections, openReceivedTransfers, sentTransfers, type InvitationRow } from "$lib/components/invitations/inbox-model";
  import {
    calendarDaysUntil,
    pendingCodeAnswer,
    pendingInvitationAnswer,
    pendingTransferAnswer,
    isTransferWithdrawing,
    sentAttentionCount,
    type InboxRowFailure,
  } from "$lib/components/invitations/inbox-row";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { isRetryableCollaborationError } from "$lib/api/collaboration";
  import { formatRelativeDays } from "$lib/i18n/formatters";
  import { stillWaiting } from "$lib/components/invitations/code-flows";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationCodes } from "$lib/stores/invitation-codes.svelte";
  import { getInvitations, type InboxDirection } from "$lib/stores/invitations.svelte";
  import { cn } from "$lib/utils";

  /**
   * The invitations inbox. Received holds new invitations, what is shared with you, ownership offers, and the codes you
   * entered that wait for approval; Sent holds the people who used your codes and the ownership offers you made. Each
   * toggle counts what waits on it, and every failure shows on the row it belongs to. On a computer, the mailbox setup
   * that invitations need sits above the inbox.
   */
  type Direction = InboxDirection;

  const AVATAR_SIZE = 28;
  /** How long a row a notification opened stays marked. */
  const HIGHLIGHT_MS = 4000;
  /** Accepting, leaving, approvals, codes, and ownership answers need a computer; a phone lists and declines. */
  const desktopActions = __GANBARU_BUILD_PLATFORM__ !== "android";
  const { t } = getLocalization();
  const invitations = getInvitations();
  const codes = getInvitationCodes();
  let direction = $state<Direction>("received");
  let inbox = $state<HTMLElement | null>(null);
  /** Whether the tab may show: it has what it lists, or the wait for it reached its limit. */
  let ready = $state(!desktopActions);

  const data = $derived(invitations.data);
  const action = $derived(invitations.action);
  const sections = $derived(data === null ? null : buildInvitationSections(data.invitations, invitations.now));
  const receivedTransfers = $derived(data === null ? [] : openReceivedTransfers(data.transfers, invitations.now));
  const sent = $derived(data === null ? [] : sentTransfers(data.transfers));
  /** Codes entered here whose invitation has not arrived; a new invitation from that inviter replaces its entry. */
  const waiting = $derived(stillWaiting(codes.waiting, data?.invitations ?? []).map(({ result, state }) => ({ ...result, state })));
  const receivedCount = $derived((sections?.offered.length ?? 0) + receivedTransfers.length);
  const sentCount = $derived(sentAttentionCount(data?.approvals ?? []));
  const receivedEmpty = $derived(
    sections !== null && sections.offered.length + sections.active.length + sections.past.length + receivedTransfers.length + waiting.length === 0,
  );
  const sentEmpty = $derived(data !== null && data.approvals.length + sent.length === 0);
  const failure = $derived(invitations.failure);
  const directions = $derived<readonly { id: Direction; label: string; count: number }[]>([
    { id: "received", label: t("contacts.invitations.received"), count: receivedCount },
    { id: "sent", label: t("contacts.invitations.sent"), count: sentCount },
  ]);
  const directionTabs: HTMLButtonElement[] = $state([]);

  /** Moves between Received and Sent with the arrow, Home, and End keys, as in a tab list. */
  function moveDirection(event: KeyboardEvent): void {
    const current = directions.findIndex((entry) => entry.id === direction);
    const last = directions.length - 1;
    const next = event.key === "ArrowRight" || event.key === "ArrowDown"
      ? (current + 1) % directions.length
      : event.key === "ArrowLeft" || event.key === "ArrowUp"
        ? (current + last) % directions.length
        : event.key === "Home" ? 0 : event.key === "End" ? last : null;
    if (next === null) return;
    event.preventDefault();
    direction = directions[next].id;
    void tick().then(() => directionTabs[next]?.focus());
  }

  onMount(() => {
    invitations.start();
    void prepareInvitationsTab().then(() => { ready = true; });
    invitations.setInboxVisible(true);
    return () => invitations.setInboxVisible(false);
  });

  /** Opens on the list a caller asked for, once. */
  $effect(() => {
    if (invitations.requestedDirection === null) return;
    const requested = invitations.takeRequestedDirection();
    if (requested !== null) direction = requested;
  });

  /** Shows the invitation a notification opened: Received, scrolled into view, and marked for a moment. */
  const highlightListed = $derived.by(() => {
    const id = invitations.highlightedId;
    if (id === null || sections === null || !ready) return null;
    return [...sections.offered, ...sections.active, ...sections.past].some((row) => row.id === id);
  });

  $effect(() => {
    const id = invitations.highlightedId;
    const listed = highlightListed;
    if (id === null || listed === null) return;
    // An invitation the list does not hold any more still opens the inbox, just without a marked row.
    if (!listed) {
      invitations.clearHighlight(id);
      return;
    }
    direction = "received";
    void tick().then(() => inbox?.querySelector(`[data-row-anchor="${CSS.escape(id)}"]`)?.scrollIntoView({ block: "nearest" }));
    const timer = setTimeout(() => invitations.clearHighlight(id), HIGHLIGHT_MS);
    return () => clearTimeout(timer);
  });

  function failureText(): string {
    return failure === null ? "" : t(`collaboration.share.error.${failure.error.code}`);
  }

  /** The failure for a row, shown only on the row the failed action targeted, with a retry only when one can succeed. */
  function rowFailure(target: InboxAction): InboxRowFailure | null {
    if (failure === null || failure.action === null || !sameActionTarget(failure.action, target)) return null;
    return {
      message: failureText(),
      onRetry: isRetryableCollaborationError(failure.error.code) ? () => invitations.retry() : undefined,
      onDismiss: () => invitations.dismissError(),
    };
  }

  /** Whether another row's action runs, so this one waits. */
  function waitsOnOther(own: unknown): boolean {
    return action !== null && own === null;
  }

  /** The project leave that waits for the next admin of each private channel the person is the last admin of. */
  let naming = $state<{ row: InvitationRow; blockers: SoleAdminChannel[] } | null>(null);

  /** Whether the row is still listed, so a late answer never leaves what the list moved past. */
  function stillListed(row: InvitationRow): boolean {
    return invitations.data?.invitations.some((invitation) => invitation.id === row.id) ?? false;
  }

  /**
   * Leaves the space of `row`. A person who is the last admin of a private channel in it names the next admin first;
   * when that list cannot be read, the leave goes on and Rust refuses it with its own reason if a channel needs one.
   */
  async function confirmLeave(row: InvitationRow): Promise<void> {
    let blockers: SoleAdminChannel[] = [];
    try {
      blockers = await listLeaveBlockers(row.id);
    } catch (error: unknown) {
      console.warn("[invitations] read the channels that need a next admin:", error);
    }
    if (blockers.length > 0) {
      if (stillListed(row)) naming = { row, blockers };
      return;
    }
    const confirmed = await requestConfirmation({
      title: t("collaboration.inbox.row.confirmLeave", row.title),
      message: t("collaboration.inbox.row.confirmLeaveMessage"),
      confirmLabel: t("collaboration.inbox.row.leave"),
      danger: true,
    });
    if (confirmed && stillListed(row)) invitations.act({ kind: "leave", id: row.id, successors: [] });
  }

  function leaveNaming(successors: ChannelSuccessor[]): void {
    const current = naming;
    naming = null;
    if (current && stillListed(current.row)) invitations.act({ kind: "leave", id: current.row.id, successors });
  }

  function transferName(offer: TransferOffer): string {
    return offer.otherName ?? t("collaboration.inbox.transfers.unknownPerson");
  }

  /** The offered item by its title, or by its kind when this vault holds no title for it. */
  function transferItem(offer: TransferOffer): string {
    if (offer.title !== null) return offer.title;
    return offer.scopeKind === null ? t("collaboration.inbox.transfers.unknownItem") : t(`collaboration.inbox.transfers.item.${offer.scopeKind}`);
  }

  function transferTitle(offer: TransferOffer): string {
    return offer.title === null && offer.scopeKind === null
      ? t("collaboration.inbox.transfers.receivedUnknownItem", transferName(offer))
      : t("collaboration.inbox.transfers.received", transferName(offer), transferItem(offer));
  }

  function sentTransferTitle(offer: TransferOffer): string {
    if (offer.state === "accepted") return t("collaboration.inbox.transfers.accepted", transferName(offer));
    return offer.title === null
      ? t("collaboration.inbox.transfers.sentUnknownItem", transferName(offer))
      : t("collaboration.inbox.transfers.sent", offer.title, transferName(offer));
  }

  async function confirmWithdrawTransfer(offer: TransferOffer): Promise<void> {
    const confirmed = await requestConfirmation({
      title: t("collaboration.inbox.transfers.confirmWithdraw", transferItem(offer)),
      message: t("collaboration.inbox.transfers.confirmWithdrawMessage", transferName(offer)),
      confirmLabel: t("collaboration.inbox.transfers.withdraw"),
      danger: true,
    });
    // The offer may have been answered while the dialog was open; withdraw only one still open.
    if (confirmed && invitations.data?.transfers.some((entry) => entry.offerId === offer.offerId && entry.direction === "sent" && entry.state === "open")) {
      invitations.act({ kind: "withdrawTransfer", offerId: offer.offerId });
    }
  }

  async function confirmTakeOwnership(offer: TransferOffer): Promise<void> {
    const item = transferItem(offer);
    const confirmed = await requestConfirmation({
      title: t("collaboration.inbox.transfers.confirm", item),
      message: t("collaboration.inbox.transfers.confirmMessage", item),
      confirmLabel: t("collaboration.inbox.transfers.accept"),
    });
    if (confirmed && invitations.data?.transfers.some((entry) => entry.offerId === offer.offerId && entry.state === "open")) {
      invitations.act({ kind: "answerTransfer", offerId: offer.offerId, accept: true });
    }
  }

  function transferExpiry(offer: TransferOffer): string | null {
    if (offer.expiresAt === null) return null;
    const days = calendarDaysUntil(Date.parse(offer.expiresAt), invitations.now);
    return days <= 0 ? t("collaboration.inbox.row.expiresToday") : t("collaboration.inbox.row.expiresIn", formatRelativeDays(t, days));
  }
</script>

{#snippet heading(text: string)}
  <h2 class="px-1 panel-heading">{text}</h2>
{/snippet}

{#snippet unreadMark(key: string)}
  {#if invitations.isUnread(key)}<span class="inbox-unread" role="img" aria-label={t("collaboration.inbox.row.unread")}></span>{/if}
{/snippet}

{#if ready}
{#if desktopActions}
  <ContactsMailboxSetup />
{/if}

<section class="inbox flex flex-col gap-4" bind:this={inbox}>
  <div class="flex items-center gap-2 px-1">
    <h2 class="panel-heading">{t("contacts.invitations.heading")}</h2>
    {#if desktopActions}
      <ContactsHeadingAction label={t("collaboration.inbox.redeem.action")} expanded={codes.redeem.phase !== "closed"} onclick={() => codes.openRedeem()} />
    {/if}
  </div>
  <div class="flex flex-col gap-3">
    <div class="px-1">
      <div class="inline-grid grid-cols-2 gap-1 rounded-md border border-border bg-card p-1 dark:bg-transparent" role="tablist" tabindex="-1" aria-label={t("contacts.invitations.heading")} onkeydown={moveDirection}>
        {#each directions as entry, index (entry.id)}
          {@const active = direction === entry.id}
          <button
            bind:this={directionTabs[index]}
            type="button"
            role="tab"
            aria-selected={active}
            tabindex={active ? 0 : -1}
            class={cn(
              "flex min-h-(--control-height) items-center justify-center rounded-sm px-3 text-center text-[0.8rem] font-medium text-muted-foreground",
              active && "bg-background text-foreground dark:bg-foreground/5",
            )}
            onclick={() => { direction = entry.id; }}
          >
            <span>{entry.label}{#if entry.count > 0}<span class="ms-1.5 text-primary">{entry.count}</span>{/if}</span>
          </button>
        {/each}
      </div>
    </div>

    <div class="flex flex-col gap-4">
      {#if failure !== null && failure.action === null}
        <div class="px-1">
          <Notice
            message={failureText()}
            onRetry={isRetryableCollaborationError(failure.error.code) ? () => invitations.retry() : undefined}
            retryLabel={t("collaboration.inbox.retry")}
            onDismiss={data === null ? undefined : () => invitations.dismissError()}
            copy={false}
          />
        </div>
      {/if}

      {#if data === null}
        {#if failure === null}<Loading label={t("collaboration.inbox.loading")} layout="rows" />{/if}
      {:else if direction === "received" && sections !== null}
        {#if receivedEmpty}
          <ContactsEmptyState title={t("collaboration.inbox.empty.receivedTitle")} description={t("collaboration.inbox.empty.receivedDescription")}>
            {#snippet icon()}<Inbox size={24} strokeWidth={1.5} />{/snippet}
          </ContactsEmptyState>
        {/if}
        {#each [
          { id: "offered", heading: t("collaboration.inbox.section.offered"), rows: sections.offered },
          { id: "active", heading: t("collaboration.inbox.section.active"), rows: sections.active },
          { id: "past", heading: t("collaboration.inbox.section.past"), rows: sections.past },
        ] as section (section.id)}
          {#if section.rows.length > 0}
            <div class="flex flex-col gap-1">
              {#if section.id === "past"}
                {@const clearing = action?.kind === "clearPast"}
                {@const clearFailure = rowFailure({ kind: "clearPast", ids: [] })}
                <div class="flex items-center justify-between gap-2">
                  {@render heading(section.heading)}
                  <button
                    type="button"
                    class="row-text-action"
                    disabled={action !== null}
                    aria-busy={clearing}
                    onclick={() => invitations.act({ kind: "clearPast", ids: section.rows.map((row) => row.id) })}
                  >
                    {#if clearing}<Loading layout="inline" delay={0} label={t("collaboration.inbox.loading")} />{/if}{t("collaboration.inbox.clearPast")}
                  </button>
                </div>
                {#if clearFailure !== null}
                  <Notice message={clearFailure.message} onRetry={clearFailure.onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={clearFailure.onDismiss} copy={false} />
                {/if}
              {:else}
                {@render heading(section.heading)}
              {/if}
              <ul class="grid">
                {#each section.rows as row (row.id)}
                  {@const pending = pendingInvitationAnswer(action, row.id)}
                  <InvitationRowView
                    {row}
                    nowMs={invitations.now}
                    unread={invitations.isUnread(`invitation:${row.id}`)}
                    highlighted={invitations.highlightedId === row.id}
                    {desktopActions}
                    {pending}
                    disabled={waitsOnOther(pending)}
                    failure={rowFailure({ kind: "accept", id: row.id })}
                    onAccept={() => invitations.act({ kind: "accept", id: row.id })}
                    onDecline={() => invitations.act({ kind: "decline", id: row.id })}
                    onLeave={() => void confirmLeave(row)}
                  />
                {/each}
              </ul>
            </div>
          {/if}
        {/each}
        {#if receivedTransfers.length > 0}
          <div class="flex flex-col gap-1">
            {@render heading(t("collaboration.inbox.transfers.receivedHeading"))}
            <ul class="grid">
              {#each receivedTransfers as offer (offer.offerId)}
                {@const pending = pendingTransferAnswer(action, offer.offerId)}
                {@const busy = pending !== null || waitsOnOther(pending)}
                {@const offerFailure = rowFailure({ kind: "answerTransfer", offerId: offer.offerId, accept: true })}
                <MemberRow name={transferTitle(offer)} detail={transferExpiry(offer)} stacked>
                  {#snippet avatar()}<SharePersonAvatar personKey={offer.ownerKey} name={transferName(offer)} hue={keyHue(offer.ownerKey)} size={AVATAR_SIZE} />{/snippet}
                  {#snippet trailing()}
                    {@render unreadMark(`transfer:${offer.offerId}`)}
                    <button type="button" class="row-text-action row-text-action-primary" disabled={busy} aria-busy={pending === true} onclick={() => void confirmTakeOwnership(offer)}>
                      {#if pending === true}<Loading layout="inline" delay={0} label={t("collaboration.inbox.loading")} />{/if}{t("collaboration.inbox.transfers.accept")}
                    </button>
                    <button type="button" class="row-text-action" disabled={busy} aria-busy={pending === false} onclick={() => invitations.act({ kind: "answerTransfer", offerId: offer.offerId, accept: false })}>
                      {#if pending === false}<Loading layout="inline" delay={0} label={t("collaboration.inbox.loading")} />{/if}{t("collaboration.inbox.transfers.decline")}
                    </button>
                  {/snippet}
                  {#snippet below()}
                    {#if offerFailure !== null}
                      <div class="inbox-row-below">
                        <Notice message={offerFailure.message} onRetry={offerFailure.onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={offerFailure.onDismiss} copy={false} />
                      </div>
                    {/if}
                  {/snippet}
                </MemberRow>
              {/each}
            </ul>
          </div>
        {/if}
        {#if waiting.length > 0}
          <ul class="grid">
            {#each waiting as entry (entry.inviterKey)}
              {@const name = entry.inviterName ?? t("collaboration.inbox.approvals.unknownPerson")}
              <MemberRow
                name={entry.state === "revoked"
                  ? t("collaboration.inbox.redeem.revoked")
                  : entry.state === "expired"
                    ? t("collaboration.inbox.redeem.expired")
                    : entry.inviterName === null
                      ? t("collaboration.inbox.redeem.waitingUnknown")
                      : t("collaboration.inbox.redeem.waiting", entry.inviterName)}
                detail={entry.state !== "waiting"
                  ? t("collaboration.inbox.redeem.revokedHint", entry.inviterName ?? t("collaboration.inbox.redeem.unknownInviter"))
                  : t("collaboration.inbox.redeem.waitingVerification", entry.verificationCode)}
                stacked
              >
                {#snippet avatar()}<SharePersonAvatar personKey={entry.inviterKey} {name} hue={keyHue(entry.inviterKey)} size={AVATAR_SIZE} />{/snippet}
                {#snippet trailing()}
                  <button type="button" class="row-text-action" onclick={() => codes.removeWaiting(entry.inviterKey)}>{t("collaboration.inbox.redeem.removeWaiting")}</button>
                {/snippet}
              </MemberRow>
            {/each}
          </ul>
        {/if}
      {:else if direction === "sent"}
        {#if sentEmpty}
          <ContactsEmptyState title={t("collaboration.inbox.empty.sentTitle")} description={t("collaboration.inbox.empty.sentDescription")}>
            {#snippet icon()}<Send size={24} strokeWidth={1.5} />{/snippet}
          </ContactsEmptyState>
        {/if}
        {#if data.approvals.length > 0}
          <div class="flex flex-col gap-1">
            {@render heading(t("collaboration.inbox.approvals.heading"))}
            <p class="px-1 text-panel-detail text-muted-foreground">{t("collaboration.inbox.approvals.description")}</p>
            <ul class="grid">
              {#each data.approvals as approval (approval.codeId)}
                {@const pending = pendingCodeAnswer(action, approval.codeId)}
                <ApprovalRow
                  {approval}
                  unread={invitations.isUnread(`approval:${approval.codeId}`)}
                  {pending}
                  disabled={waitsOnOther(pending)}
                  failure={rowFailure({ kind: "answerCode", codeId: approval.codeId, approve: true })}
                  onAnswer={(approve) => invitations.act({ kind: "answerCode", codeId: approval.codeId, approve })}
                />
              {/each}
            </ul>
          </div>
        {/if}
        {#if sent.length > 0}
          <div class="flex flex-col gap-1">
            {@render heading(t("collaboration.inbox.transfers.sentHeading"))}
            <ul class="grid">
              {#each sent as offer (offer.offerId)}
                {@const withdrawing = isTransferWithdrawing(action, offer.offerId)}
                {@const withdrawFailure = rowFailure({ kind: "withdrawTransfer", offerId: offer.offerId })}
                <MemberRow name={sentTransferTitle(offer)} detail={offer.state === "open" ? transferExpiry(offer) : null} stacked>
                  {#snippet avatar()}<SharePersonAvatar personKey={offer.candidateKey} name={transferName(offer)} hue={keyHue(offer.candidateKey)} size={AVATAR_SIZE} />{/snippet}
                  {#snippet trailing()}
                    {#if offer.state === "open" && desktopActions}
                      <button type="button" class="row-text-action" disabled={withdrawing || action !== null} aria-busy={withdrawing} onclick={() => void confirmWithdrawTransfer(offer)}>
                        {#if withdrawing}<Loading layout="inline" delay={0} label={t("collaboration.inbox.loading")} />{/if}{t("collaboration.inbox.transfers.withdraw")}
                      </button>
                    {/if}
                  {/snippet}
                  {#snippet below()}
                    {#if withdrawFailure !== null}
                      <div class="inbox-row-below">
                        <Notice message={withdrawFailure.message} onRetry={withdrawFailure.onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={withdrawFailure.onDismiss} copy={false} />
                      </div>
                    {/if}
                  {/snippet}
                </MemberRow>
              {/each}
            </ul>
          </div>
        {/if}
      {/if}
    </div>
  </div>
</section>
{/if}

{#if desktopActions}<RedeemCodeDialog />{/if}
{#if naming}<LeaveSuccessorsDialog title={naming.row.title} blockers={naming.blockers} onLeave={leaveNaming} onClose={() => { naming = null; }} />{/if}

<style>
  .inbox { container-type: inline-size; }
  .inbox :global(.inbox-unread) { width: 0.5rem; height: 0.5rem; flex: 0 0 auto; margin-inline-end: 0.25rem; border-radius: 9999px; background: var(--primary); }
  .inbox :global(.inbox-row-below) { display: flex; flex-direction: column; gap: 0.25rem; padding-block-end: 0.375rem; padding-inline: calc(0.375rem + 28px + 0.6rem) 0.375rem; }
  /* A narrow inbox moves a row's answers under its text, so the title keeps its width. */
  @container (max-width: 26rem) {
    .inbox :global(.member-item:has(.row-text-action) .member-row) { flex-wrap: wrap; }
    .inbox :global(.member-item:has(.row-text-action) .member-trailing) { width: 100%; justify-content: flex-end; }
    .inbox :global(.inbox-row-below) { padding-inline: 0.375rem; }
  }
</style>
