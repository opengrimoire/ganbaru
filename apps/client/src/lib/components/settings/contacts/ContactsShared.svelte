<script lang="ts">
  import { listLeaveBlockers, type ChannelSuccessor, type SoleAdminChannel, type TransferOffer } from "$lib/api/collaboration";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import InvitationRowView from "$lib/components/invitations/InvitationRowView.svelte";
  import LeaveSuccessorsDialog from "$lib/components/invitations/LeaveSuccessorsDialog.svelte";
  import RowButton from "$lib/components/invitations/RowButton.svelte";
  import type { WaitingCode } from "$lib/components/invitations/code-flows";
  import type { InvitationRow } from "$lib/components/invitations/inbox-model";
  import { expiryText, isTransferWithdrawing, pendingInvitationAnswer } from "$lib/components/invitations/inbox-row";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { SETTINGS_ROW_AVATAR_SIZE } from "$lib/components/updates/DeviceAvatar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationCodes } from "$lib/stores/invitation-codes.svelte";
  import { getInvitations } from "$lib/stores/invitations.svelte";
  import { isFinished, type ContactsPageRows } from "./contacts-page";
  import { rowFailure } from "./invitation-row-state";
  import { sentTransferTitle, transferItem, transferName } from "./transfer-text";

  /** What other people share with this person, the codes that wait for an approval, and the ownership offers this person made. */
  let { rows, desktopActions }: { rows: ContactsPageRows; desktopActions: boolean } = $props();

  const { t } = getLocalization();
  const invitations = getInvitations();
  const codes = getInvitationCodes();
  const action = $derived(invitations.action);
  const count = $derived(rows.shared.length + rows.codes.length + rows.sentOffers.length);

  /** The leave that waits for the next admin of each private channel the person is the last admin of. */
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

  async function confirmWithdraw(offer: TransferOffer): Promise<void> {
    const confirmed = await requestConfirmation({
      title: t("collaboration.inbox.transfers.confirmWithdraw", transferItem(t, offer)),
      message: t("collaboration.inbox.transfers.confirmWithdrawMessage", transferName(t, offer)),
      confirmLabel: t("collaboration.inbox.transfers.withdraw"),
      danger: true,
    });
    // The offer may have been answered while the dialog was open; withdraw only one still open.
    if (confirmed && invitations.data?.transfers.some((entry) => entry.offerId === offer.offerId && entry.direction === "sent" && entry.state === "open")) {
      invitations.act({ kind: "withdrawTransfer", offerId: offer.offerId });
    }
  }

  function codeTitle({ state, result }: WaitingCode): string {
    if (state === "revoked") return t("collaboration.inbox.redeem.revoked");
    if (state === "expired") return t("collaboration.inbox.redeem.expired");
    return result.inviterName === null ? t("collaboration.inbox.redeem.waitingUnknown") : t("collaboration.inbox.redeem.waiting", result.inviterName);
  }

  function codeDetail({ state, result }: WaitingCode): string {
    return state === "waiting"
      ? t("collaboration.inbox.redeem.waitingVerification", result.verificationCode)
      : t("collaboration.inbox.redeem.revokedHint", result.inviterName ?? t("collaboration.inbox.redeem.unknownInviter"));
  }

  function clearing(id: string): boolean {
    return action?.kind === "clearPast" && action.ids.includes(id);
  }
</script>

<div class="flex min-w-0 flex-col gap-2">
  <SettingsActionRow label={t("contacts.page.shared")} description={t("contacts.page.sharedDescription")} />
  {#if count > 0}
    <ul class="grid">
      {#each rows.shared as row (row.id)}
        {@const finished = isFinished(row)}
        {@const pending = pendingInvitationAnswer(action, row.id)}
        <InvitationRowView
          {row}
          nowMs={invitations.now}
          highlighted={invitations.highlightedId === row.id}
          {desktopActions}
          {pending}
          dismissing={clearing(row.id)}
          disabled={action !== null && pending === null}
          failure={rowFailure(t, finished ? { kind: "clearPast", ids: [row.id] } : { kind: "leave", id: row.id, successors: [] })}
          onLeave={() => void confirmLeave(row)}
          onDismiss={finished ? () => invitations.act({ kind: "clearPast", ids: [row.id] }) : undefined}
        />
      {/each}
      {#each rows.codes as code (code.result.inviterKey)}
        {@const { inviterKey, inviterName } = code.result}
        <MemberRow name={codeTitle(code)} detail={codeDetail(code)} stacked>
          {#snippet avatar()}<SharePersonAvatar personKey={inviterKey} name={inviterName ?? t("collaboration.inbox.approvals.unknownPerson")} hue={keyHue(inviterKey)} size={SETTINGS_ROW_AVATAR_SIZE} />{/snippet}
          {#snippet trailing()}<RowButton label={t("collaboration.inbox.redeem.removeWaiting")} onclick={() => codes.removeWaiting(inviterKey)} />{/snippet}
        </MemberRow>
      {/each}
      {#each rows.sentOffers as offer (offer.offerId)}
        {@const failure = rowFailure(t, { kind: "withdrawTransfer", offerId: offer.offerId })}
        <MemberRow name={sentTransferTitle(t, offer)} detail={offer.state === "open" ? expiryText(t, offer.expiresAt, invitations.now) : null} stacked>
          {#snippet avatar()}<SharePersonAvatar personKey={offer.candidateKey} name={transferName(t, offer)} hue={keyHue(offer.candidateKey)} size={SETTINGS_ROW_AVATAR_SIZE} />{/snippet}
          {#snippet trailing()}
            {#if offer.state === "open" && desktopActions}
              <RowButton label={t("collaboration.inbox.transfers.withdraw")} running={isTransferWithdrawing(action, offer.offerId)} disabled={action !== null} onclick={() => void confirmWithdraw(offer)} />
            {/if}
          {/snippet}
          {#snippet below()}
            {#if failure !== null}
              <div class="inbox-row-below">
                <Notice message={failure.message} onRetry={failure.onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={failure.onDismiss} copy={false} />
              </div>
            {/if}
          {/snippet}
        </MemberRow>
      {/each}
    </ul>
  {/if}
</div>

{#if naming}<LeaveSuccessorsDialog title={naming.row.title} blockers={naming.blockers} onLeave={leaveNaming} onClose={() => { naming = null; }} />{/if}
