<script lang="ts">
  import { onMount } from "svelte";
  import Inbox from "@lucide/svelte/icons/inbox";
  import Send from "@lucide/svelte/icons/send";
  import type { TransferOffer } from "$lib/api/collaboration";
  import ContactsEmptyState from "$lib/components/contacts/ContactsEmptyState.svelte";
  import ContactsHeadingAction from "$lib/components/contacts/ContactsHeadingAction.svelte";
  import ApprovalRow from "$lib/components/invitations/ApprovalRow.svelte";
  import InvitationRowView from "$lib/components/invitations/InvitationRowView.svelte";
  import RedeemCodeDialog from "$lib/components/invitations/RedeemCodeDialog.svelte";
  import { sameActionTarget, type InboxAction } from "$lib/components/invitations/inbox-flow";
  import { buildInvitationSections, openReceivedTransfers, sentTransfers } from "$lib/components/invitations/inbox-model";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationCodes } from "$lib/stores/invitation-codes.svelte";
  import { getInvitations } from "$lib/stores/invitations.svelte";
  import { cn } from "$lib/utils";

  /**
   * The invitations inbox. Received holds invitations with their join progress, ownership offers to answer, and the
   * redeem action; Sent holds the people who used a code and wait for approval and the ownership offers made.
   */
  type Direction = "received" | "sent";

  const { t } = getLocalization();
  const invitations = getInvitations();
  const codes = getInvitationCodes();
  const directions: readonly { id: Direction; label: () => string }[] = [
    { id: "received", label: () => t("contacts.invitations.received") },
    { id: "sent", label: () => t("contacts.invitations.sent") },
  ];
  let direction = $state<Direction>("received");

  const data = $derived(invitations.data);
  const sections = $derived(data === null ? null : buildInvitationSections(data.invitations, invitations.now));
  const receivedTransfers = $derived(data === null ? [] : openReceivedTransfers(data.transfers, invitations.now));
  const sent = $derived(data === null ? [] : sentTransfers(data.transfers));
  const receivedEmpty = $derived(
    sections !== null && sections.offered.length + sections.active.length + sections.past.length + receivedTransfers.length === 0,
  );
  const sentEmpty = $derived(data !== null && data.approvals.length === 0 && sent.length === 0);
  const failure = $derived(invitations.failure);
  const failureText = $derived(failure === null ? null : t(`collaboration.share.error.${failure.error.code}`));
  const sentWaiting = $derived((data?.approvals ?? []).length + sent.length);

  onMount(() => {
    invitations.start();
    invitations.refreshClock();
  });

  /** The failure text for a row, shown only on the row the failed action targeted. */
  function rowFailure(action: InboxAction): string | null {
    if (failure === null || failure.action === null) return null;
    return sameActionTarget(failure.action, action) ? failureText : null;
  }

  function transferName(offer: TransferOffer): string {
    return offer.otherName ?? t("collaboration.inbox.transfers.unknownPerson");
  }
</script>

<section class="flex flex-col gap-4">
  <div class="flex items-center gap-2 px-1">
    <h2 class="text-[0.866667rem] font-semibold text-foreground">{t("contacts.invitations.heading")}</h2>
    <ContactsHeadingAction label={t("collaboration.inbox.redeem.action")} expanded={codes.redeem.phase !== "closed"} onclick={() => codes.openRedeem()} />
  </div>
  <div class="flex flex-col gap-3">
    <div class="px-1">
      <div class="inline-grid grid-cols-2 gap-1 rounded-md border border-border bg-card p-1 dark:bg-transparent" role="tablist" aria-label={t("contacts.invitations.heading")}>
        {#each directions as entry (entry.id)}
          {@const active = direction === entry.id}
          <button
            type="button"
            role="tab"
            aria-selected={active}
            class={cn(
              "flex min-h-(--control-height) items-center justify-center rounded-sm px-3 text-center text-[0.8rem] font-medium text-muted-foreground",
              active && "bg-background text-foreground dark:bg-foreground/5",
            )}
            onclick={() => { direction = entry.id; }}
          >
            <span>{entry.label()}{#if entry.id === "sent" && sentWaiting > 0}<span class="ms-1.5 text-primary">{sentWaiting}</span>{/if}</span>
          </button>
        {/each}
      </div>
    </div>

    <div class="flex flex-col gap-3 px-1">
      {#if failure !== null && failure.action === null}
        <Notice message={failureText ?? ""} onRetry={() => invitations.retry()} retryLabel={t("collaboration.inbox.retry")} onDismiss={data === null ? undefined : () => invitations.dismissError()} copy={false} />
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
            <div class="menu-label -mx-2">{section.heading}</div>
            <ul class="grid divide-y divide-border/60">
              {#each section.rows as row (row.id)}
                <InvitationRowView
                  {row}
                  busy={invitations.busy}
                  failureText={rowFailure({ kind: "accept", id: row.id }) ?? rowFailure({ kind: "leave", id: row.id })}
                  onAccept={() => invitations.act({ kind: "accept", id: row.id })}
                  onDecline={() => invitations.act({ kind: "decline", id: row.id })}
                  onLeave={() => invitations.act({ kind: "leave", id: row.id })}
                  onRetry={() => invitations.retry()}
                  onDismissFailure={() => invitations.dismissError()}
                />
              {/each}
            </ul>
          {/if}
        {/each}
        {#if receivedTransfers.length > 0}
          <div class="menu-label -mx-2">{t("collaboration.inbox.transfers.receivedHeading")}</div>
          <ul class="grid divide-y divide-border/60">
            {#each receivedTransfers as offer (offer.offerId)}
              {@const failureForOffer = rowFailure({ kind: "answerTransfer", offerId: offer.offerId, accept: true })}
              <li class="flex flex-col gap-2 py-2">
                <p class="truncate text-panel font-medium" dir="auto">{t("collaboration.inbox.transfers.received", transferName(offer))}</p>
                {#if failureForOffer !== null}
                  <Notice message={failureForOffer} onRetry={() => invitations.retry()} retryLabel={t("collaboration.inbox.retry")} onDismiss={() => invitations.dismissError()} copy={false} />
                {/if}
                <div class="flex flex-wrap gap-2">
                  <button type="button" class="inline-flex h-(--control-height) items-center rounded-floating-item bg-primary px-3 text-panel-detail font-medium text-primary-foreground disabled:opacity-40" disabled={invitations.busy} onclick={() => invitations.act({ kind: "answerTransfer", offerId: offer.offerId, accept: true })}>{t("collaboration.inbox.transfers.accept")}</button>
                  <button type="button" class="inline-flex h-(--control-height) items-center rounded-floating-item border border-border px-3 text-panel-detail font-medium disabled:opacity-40" disabled={invitations.busy} onclick={() => invitations.act({ kind: "answerTransfer", offerId: offer.offerId, accept: false })}>{t("collaboration.inbox.transfers.decline")}</button>
                </div>
              </li>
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
          <div class="menu-label -mx-2">{t("collaboration.inbox.approvals.heading")}</div>
          <p class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.approvals.description")}</p>
          <ul class="grid divide-y divide-border/60">
            {#each data.approvals as approval (approval.codeId)}
              <ApprovalRow
                {approval}
                busy={invitations.busy}
                failureText={rowFailure({ kind: "answerCode", codeId: approval.codeId, approve: true })}
                onAnswer={(approve) => invitations.act({ kind: "answerCode", codeId: approval.codeId, approve })}
                onRetry={() => invitations.retry()}
                onDismissFailure={() => invitations.dismissError()}
              />
            {/each}
          </ul>
        {/if}
        {#if sent.length > 0}
          <div class="menu-label -mx-2">{t("collaboration.inbox.transfers.sentHeading")}</div>
          <ul class="grid divide-y divide-border/60">
            {#each sent as offer (offer.offerId)}
              <li class="py-2">
                <p class="truncate text-panel" dir="auto">
                  {offer.state === "accepted" ? t("collaboration.inbox.transfers.accepted", transferName(offer)) : t("collaboration.inbox.transfers.sent", transferName(offer))}
                </p>
              </li>
            {/each}
          </ul>
        {/if}
      {/if}
    </div>
  </div>
</section>

<RedeemCodeDialog />
