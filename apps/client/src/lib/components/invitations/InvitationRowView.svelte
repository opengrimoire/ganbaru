<script lang="ts">
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatRelativeDays } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import { canAnswer, canLeave, type InvitationProgress, type InvitationRow } from "./inbox-model";
  import { calendarDaysUntil, joinStall, type InboxRowFailure } from "./inbox-row";

  /**
   * One received invitation, laid out like a Contacts row: the inviter's avatar, the item's title, and one line saying
   * who sent it, what it is, the access, and when it expires. A sender who is not a contact gets their verification code
   * to check and a quiet Accept. Where accepting needs a computer, the row offers Decline and says so. Only this row
   * waits while its own answer runs; the parent confirms Leave before calling it.
   */
  let {
    row,
    nowMs,
    unread,
    highlighted = false,
    desktopActions = true,
    pending,
    disabled,
    failure,
    onAccept,
    onDecline,
    onLeave,
  }: {
    row: InvitationRow;
    nowMs: number;
    /** The invitation was new when the inbox opened. */
    unread: boolean;
    /** A notification opened this invitation. */
    highlighted?: boolean;
    /** Whether accepting and leaving work here; on a phone only Decline does. */
    desktopActions?: boolean;
    /** The answer running for this row, if any. */
    pending: "accept" | "decline" | "leave" | null;
    /** Another row's answer is running, and this one waits. */
    disabled: boolean;
    failure: InboxRowFailure | null;
    onAccept: () => void;
    onDecline: () => void;
    onLeave: () => void;
  } = $props();

  const AVATAR_SIZE = 28;
  const { t } = getLocalization();
  const sync = getSync();

  const joiningHere = $derived(row.progress.kind === "joining" && row.progress.here);
  const stall = $derived(joinStall(row.progress, sync.status.state));

  $effect(() => {
    if (joiningHere) return sync.subscribe();
  });

  const inviterName = $derived(row.inviterName ?? t("collaboration.share.unknownPerson"));
  const answerable = $derived(canAnswer(row));
  const leavable = $derived(desktopActions && canLeave(row));
  const trusted = $derived(row.sender !== "unknown");
  const busy = $derived(pending !== null || disabled);

  function expiryText(): string {
    const days = calendarDaysUntil(Date.parse(row.expiresAt), nowMs);
    return days <= 0 ? t("collaboration.inbox.row.expiresToday") : t("collaboration.inbox.row.expiresIn", formatRelativeDays(t, days));
  }

  const caption = $derived.by(() => {
    const parts = [row.inviterName === null ? t("collaboration.inbox.row.fromUnknown") : t("collaboration.inbox.row.from", row.inviterName)];
    if (row.scopeKind !== null) parts.push(t(`collaboration.inbox.scopeKind.${row.scopeKind}`));
    parts.push(row.level === null ? t("collaboration.inbox.row.customAccess") : t(`collaboration.share.level.${row.level}`));
    if (answerable) parts.push(expiryText());
    return parts.join(" · ");
  });

  function progressText(progress: InvitationProgress): string | null {
    switch (progress.kind) {
      case "offered":
        return null;
      case "expired":
        return t("collaboration.inbox.progress.expired");
      case "declined":
        return t("collaboration.inbox.progress.declined");
      case "joining":
        return progress.here ? t("collaboration.inbox.progress.joining") : t("collaboration.inbox.progress.joiningElsewhere");
      case "joined":
        return progress.here ? t("collaboration.inbox.progress.joined") : t("collaboration.inbox.progress.joinedElsewhere");
      case "ended":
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

{#snippet spinner(kind: "accept" | "decline" | "leave")}
  {#if pending === kind}<Loading layout="inline" delay={0} label={t("collaboration.inbox.loading")} />{/if}
{/snippet}

<MemberRow name={row.title} detail={caption} stacked {highlighted} anchor={row.id}>
  {#snippet avatar()}<SharePersonAvatar personKey={row.inviterKey} name={inviterName} hue={keyHue(row.inviterKey)} size={AVATAR_SIZE} />{/snippet}
  {#snippet trailing()}
    {#if unread}<span class="inbox-unread" role="img" aria-label={t("collaboration.inbox.row.unread")}></span>{/if}
    {#if answerable}
      {#if desktopActions}
        <button type="button" class={["row-text-action", trusted && "row-text-action-primary"]} disabled={busy} aria-busy={pending === "accept"} onclick={onAccept}>{@render spinner("accept")}{t("collaboration.inbox.row.accept")}</button>
      {/if}
      <button type="button" class="row-text-action" disabled={busy} aria-busy={pending === "decline"} onclick={onDecline}>{@render spinner("decline")}{t("collaboration.inbox.row.decline")}</button>
    {:else if leavable}
      <button type="button" class="row-text-action" disabled={busy} aria-busy={pending === "leave"} onclick={onLeave}>{@render spinner("leave")}{t("collaboration.inbox.row.leave")}</button>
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
        {#if stall === "paused"}
          <Notice tone="warning" role="status" copy={false} message={t("collaboration.inbox.progress.joinPaused")} onRetry={() => sync.setPaused(false)} retryLabel={t("collaboration.inbox.progress.joinResume")} />
        {:else if stall === "failing"}
          <Notice tone="warning" role="status" copy={false} message={t("collaboration.inbox.progress.joinFailing")} onRetry={() => sync.requestSync()} retryLabel={t("collaboration.inbox.retry")} />
        {:else if progress !== null}<p class="text-panel-detail text-muted-foreground" role="status">{progress}</p>{/if}
        {#if failure !== null}
          <Notice message={failure.message} onRetry={failure.onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={failure.onDismiss} copy={false} />
        {/if}
      </div>
    {/if}
  {/snippet}
</MemberRow>
