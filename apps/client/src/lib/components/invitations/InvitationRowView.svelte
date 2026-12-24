<script lang="ts">
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { SETTINGS_ROW_AVATAR_SIZE } from "$lib/components/updates/DeviceAvatar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import { canAnswer, canLeave, type InvitationProgress, type InvitationRow } from "./inbox-model";
  import { expiryText, isJoinPaused, type InboxRowFailure } from "./inbox-row";
  import RowButton from "./RowButton.svelte";
  import RowMenu from "./RowMenu.svelte";

  /**
   * One received invitation. While it can be answered it reads as a sentence, who invited the person to what, with the
   * kind, the access, and the expiry under it; afterwards it is the item and who shares it. A sender who is not a
   * contact gets their verification code to check and a quiet Accept. Where accepting needs a computer, the row offers
   * Decline and says so. Only this row waits while its own answer runs; the parent confirms Leave before running it.
   */
  let {
    row,
    nowMs,
    unread = false,
    highlighted = false,
    desktopActions = true,
    pending,
    dismissing = false,
    disabled,
    failure,
    onAccept,
    onDecline,
    onLeave,
    onDismiss,
  }: {
    row: InvitationRow;
    nowMs: number;
    /** The invitation was new when the page opened. */
    unread?: boolean;
    /** A notification opened this invitation. */
    highlighted?: boolean;
    /** Whether accepting and leaving work here; on a phone only Decline does. */
    desktopActions?: boolean;
    /** The answer running for this row, if any. */
    pending: "accept" | "decline" | "leave" | null;
    /** The finished row is leaving the list. */
    dismissing?: boolean;
    /** Another row's answer is running, and this one waits. */
    disabled: boolean;
    failure: InboxRowFailure | null;
    onAccept?: () => void;
    onDecline?: () => void;
    onLeave?: () => void;
    /** Takes a finished row off the list; absent while the row is not over. */
    onDismiss?: () => void;
  } = $props();

  const { t } = getLocalization();
  const sync = getSync();

  const joiningHere = $derived(row.progress.kind === "joining" && row.progress.here);
  const joinPaused = $derived(isJoinPaused(row.progress, sync.status));

  $effect(() => {
    if (joiningHere) return sync.subscribe();
  });

  const inviterName = $derived(row.inviterName ?? t("collaboration.share.unknownPerson"));
  const answerable = $derived(canAnswer(row));
  const leavable = $derived(desktopActions && onLeave !== undefined && canLeave(row));
  const trusted = $derived(row.sender !== "unknown");
  const busy = $derived(pending !== null || disabled);

  const title = $derived.by(() => {
    if (!answerable) return row.title;
    return row.inviterName === null
      ? t("collaboration.inbox.row.invitedUnknown", row.title)
      : t("collaboration.inbox.row.invited", row.inviterName, row.title);
  });

  const caption = $derived.by(() => {
    const kind = row.scopeKind === null ? null : t(`collaboration.inbox.scopeKind.${row.scopeKind}`);
    if (answerable) {
      const access = row.level === null ? t("collaboration.inbox.row.customAccess") : t(`collaboration.share.level.${row.level}`);
      return [kind, access, expiryText(t, row.expiresAt, nowMs)].filter((part) => part !== null).join(" · ");
    }
    if (kind === null) return row.inviterName;
    return row.inviterName === null ? t("collaboration.inbox.row.sharedByUnknown", kind) : t("collaboration.inbox.row.sharedBy", kind, row.inviterName);
  });

  /** What the row says about its state, or null when the place it is listed in says it already. */
  function progressText(progress: InvitationProgress): string | null {
    switch (progress.kind) {
      case "offered":
      case "declined":
        return null;
      case "expired":
        return t("collaboration.inbox.progress.expired");
      case "joining":
        return progress.here ? t("collaboration.inbox.progress.joining") : t("collaboration.inbox.progress.joiningElsewhere");
      case "joined":
        return progress.here ? null : t("collaboration.inbox.progress.joinedElsewhere");
      case "ended":
        if (progress.end === "left") return null;
        if (progress.end === "refused") {
          return row.inviterName === null ? t("collaboration.inbox.progress.refusedUnknown") : t("collaboration.inbox.progress.refused", row.inviterName);
        }
        return t(`collaboration.inbox.progress.${progress.end}`);
    }
  }

  const progress = $derived(progressText(row.progress));
  /** Asks to check the sender's code only while the invitation can be answered and the sender is not a contact. */
  const checkCode = $derived(answerable && !trusted);
  const acceptElsewhere = $derived(answerable && !desktopActions);
  const hasBelow = $derived(checkCode || acceptElsewhere || progress !== null || failure !== null);
</script>

<MemberRow name={title} detail={caption} stacked {highlighted} anchor={row.id}>
  {#snippet avatar()}<SharePersonAvatar personKey={row.inviterKey} name={inviterName} hue={keyHue(row.inviterKey)} size={SETTINGS_ROW_AVATAR_SIZE} />{/snippet}
  {#snippet trailing()}
    {#if unread}<span class="inbox-unread" role="img" aria-label={t("collaboration.inbox.row.unread")}></span>{/if}
    {#if answerable}
      <RowButton label={t("collaboration.inbox.row.decline")} running={pending === "decline"} disabled={busy} onclick={() => onDecline?.()} />
      {#if desktopActions}
        <RowButton label={t("collaboration.inbox.row.accept")} primary={trusted} running={pending === "accept"} disabled={busy} onclick={() => onAccept?.()} />
      {/if}
    {:else if leavable}
      <RowMenu name={row.title} disabled={busy} items={[{ label: t("collaboration.inbox.row.leave"), destructive: true, onSelect: () => onLeave?.() }]} />
    {:else if onDismiss}
      <RowButton label={t("collaboration.inbox.row.dismiss")} running={dismissing} disabled={busy} onclick={onDismiss} />
    {/if}
  {/snippet}
  {#snippet below()}
    {#if hasBelow}
      <div class="inbox-row-below">
        {#if checkCode}
          {#if row.senderCode === null}
            <p class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.row.held")}</p>
          {:else}
            <p class="text-panel-detail wrap-break-word text-muted-foreground">{t("collaboration.inbox.row.checkCode")} <span class="font-mono font-semibold tracking-[0.2em] text-foreground tabular-nums">{row.senderCode}</span></p>
          {/if}
        {/if}
        {#if acceptElsewhere}<p class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.row.acceptOnComputer")}</p>{/if}
        {#if joinPaused}
          <Notice tone="warning" role="status" copy={false} message={t("collaboration.inbox.progress.joinPaused")} onRetry={() => sync.setPaused(false)} retryLabel={t("collaboration.inbox.progress.joinResume")} />
        {:else if progress !== null}<p class="text-panel-detail text-muted-foreground" role="status">{progress}</p>{/if}
        {#if failure !== null}
          <Notice message={failure.message} onRetry={failure.onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={failure.onDismiss} copy={false} />
        {/if}
      </div>
    {/if}
  {/snippet}
</MemberRow>
