<script lang="ts">
  import type { TransferOffer } from "$lib/api/collaboration";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import ApprovalRow from "$lib/components/invitations/ApprovalRow.svelte";
  import InvitationRowView from "$lib/components/invitations/InvitationRowView.svelte";
  import RowButton from "$lib/components/invitations/RowButton.svelte";
  import RowMenu from "$lib/components/invitations/RowMenu.svelte";
  import { expiryText, pendingCodeAnswer, pendingInvitationAnswer, pendingTransferAnswer } from "$lib/components/invitations/inbox-row";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { SETTINGS_ROW_AVATAR_SIZE } from "$lib/components/updates/DeviceAvatar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getInvitations } from "$lib/stores/invitations.svelte";
  import type { ContactsPageRows } from "./contacts-page";
  import { rowRevision, runContactChange, trustDefaults } from "./contact-actions";
  import { rowFailure } from "./invitation-row-state";
  import { receivedTransferTitle, transferItem, transferName } from "./transfer-text";

  /** Everything that waits for this person's answer: contact requests, invitations, people who used a code, and ownership offers. */
  let { rows, desktopActions, onBlock }: {
    rows: ContactsPageRows;
    desktopActions: boolean;
    onBlock: (person: { publicKey: string; displayName: string }) => void;
  } = $props();

  const { t } = getLocalization();
  const contacts = getContacts();
  const invitations = getInvitations();
  const action = $derived(invitations.action);
  const count = $derived(contacts.receivedPending.length + rows.invitations.length + rows.approvals.length + rows.offers.length);

  async function confirmTakeOwnership(offer: TransferOffer): Promise<void> {
    const item = transferItem(t, offer);
    const confirmed = await requestConfirmation({
      title: t("collaboration.inbox.transfers.confirm", item),
      message: t("collaboration.inbox.transfers.confirmMessage", item),
      confirmLabel: t("collaboration.inbox.transfers.accept"),
    });
    // The offer may have been withdrawn while the dialog was open.
    if (confirmed && invitations.data?.transfers.some((entry) => entry.offerId === offer.offerId && entry.state === "open")) {
      invitations.act({ kind: "answerTransfer", offerId: offer.offerId, accept: true });
    }
  }
</script>

<div class="flex min-w-0 flex-col gap-2">
  <SettingsActionRow label={t("contacts.page.waiting")} description={t("contacts.page.waitingDescription")} />
  {#if invitations.data === null && invitations.failure === null}<Loading label={t("contacts.page.loading")} layout="rows" />{/if}
  {#if count > 0}
    <ul class="grid">
      {#each contacts.receivedPending as request (request.id)}
        <MemberRow name={t("contacts.list.wantsToConnect", request.displayName)} detail={t("contacts.list.compareCode", request.verificationCode)} stacked>
          {#snippet avatar()}<PersonAvatar displayName={request.displayName} color={request.color} size={SETTINGS_ROW_AVATAR_SIZE} />{/snippet}
          {#snippet trailing()}
            <RowMenu name={request.displayName} items={[{ label: t("contacts.list.block"), destructive: true, onSelect: () => onBlock(request) }]} />
            <RowButton label={t("contacts.invitations.decline")} onclick={() => void runContactChange(() => contacts.decline(rowRevision(request)))} />
            <RowButton label={t("contacts.invitations.accept")} primary onclick={() => void runContactChange(() => contacts.accept(rowRevision(request), trustDefaults()))} />
          {/snippet}
        </MemberRow>
      {/each}
      {#each rows.invitations as row (row.id)}
        {@const pending = pendingInvitationAnswer(action, row.id)}
        <InvitationRowView
          {row}
          nowMs={invitations.now}
          unread={invitations.isUnread(`invitation:${row.id}`)}
          highlighted={invitations.highlightedId === row.id}
          {desktopActions}
          {pending}
          disabled={action !== null && pending === null}
          failure={rowFailure(t, { kind: "accept", id: row.id })}
          onAccept={() => invitations.act({ kind: "accept", id: row.id })}
          onDecline={() => invitations.act({ kind: "decline", id: row.id })}
        />
      {/each}
      {#each rows.approvals as approval (approval.codeId)}
        {@const pending = pendingCodeAnswer(action, approval.codeId)}
        <ApprovalRow
          {approval}
          unread={invitations.isUnread(`approval:${approval.codeId}`)}
          {pending}
          disabled={action !== null && pending === null}
          failure={rowFailure(t, { kind: "answerCode", codeId: approval.codeId, approve: true })}
          onAnswer={(approve) => invitations.act({ kind: "answerCode", codeId: approval.codeId, approve })}
        />
      {/each}
      {#each rows.offers as offer (offer.offerId)}
        {@const pending = pendingTransferAnswer(action, offer.offerId)}
        {@const failure = rowFailure(t, { kind: "answerTransfer", offerId: offer.offerId, accept: true })}
        <MemberRow name={receivedTransferTitle(t, offer)} detail={expiryText(t, offer.expiresAt, invitations.now)} stacked>
          {#snippet avatar()}<SharePersonAvatar personKey={offer.ownerKey} name={transferName(t, offer)} hue={keyHue(offer.ownerKey)} size={SETTINGS_ROW_AVATAR_SIZE} />{/snippet}
          {#snippet trailing()}
            {#if invitations.isUnread(`transfer:${offer.offerId}`)}<span class="inbox-unread" role="img" aria-label={t("collaboration.inbox.row.unread")}></span>{/if}
            <RowButton label={t("collaboration.inbox.transfers.decline")} running={pending === false} disabled={action !== null} onclick={() => invitations.act({ kind: "answerTransfer", offerId: offer.offerId, accept: false })} />
            <RowButton label={t("collaboration.inbox.transfers.accept")} primary running={pending === true} disabled={action !== null} onclick={() => void confirmTakeOwnership(offer)} />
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
