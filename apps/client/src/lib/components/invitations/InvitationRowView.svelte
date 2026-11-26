<script lang="ts">
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatRelativeDays } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { canAnswer, canLeave, type InvitationProgress, type InvitationRow } from "./inbox-model";
  import type { InboxRowFailure } from "./inbox-row";

  /**
   * One received invitation, laid out like a Contacts row: the inviter's avatar, the item's title, and one line saying
   * who sent it, what it is, the access, and when it expires. A sender who is not a contact gets the code to check and
   * a quiet Accept. Only this row waits while its own answer runs; the parent confirms Leave before calling it.
   */
  let {
    row,
    nowMs,
    unread,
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
    /** The answer running for this row, if any. */
    pending: "accept" | "decline" | "leave" | null;
    /** Another row's answer is running, and this one waits. */
    disabled: boolean;
    failure: InboxRowFailure | null;
    onAccept: () => void;
    onDecline: () => void;
    onLeave: () => void;
  } = $props();

  const DAY_MS = 86_400_000;
  const AVATAR_SIZE = 28;
  const { t } = getLocalization();

  const inviterName = $derived(row.inviterName ?? t("collaboration.share.unknownPerson"));
  const answerable = $derived(canAnswer(row));
  const leavable = $derived(canLeave(row));
  const trusted = $derived(!row.held && row.inviterName !== null);
  const busy = $derived(pending !== null || disabled);

  function expiryText(): string {
    const days = Math.ceil((Date.parse(row.expiresAt) - nowMs) / DAY_MS);
    return days <= 1 ? t("collaboration.inbox.row.expiresToday") : t("collaboration.inbox.row.expiresIn", formatRelativeDays(t, days));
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
  const trustLine = $derived.by(() => {
    if (!answerable || trusted) return null;
    return row.verificationCode === null ? t("collaboration.inbox.row.held") : t("collaboration.inbox.row.notContact", row.verificationCode);
  });
</script>

{#snippet spinner(kind: "accept" | "decline" | "leave")}
  {#if pending === kind}<Loading layout="inline" delay={0} label={t("collaboration.inbox.loading")} />{/if}
{/snippet}

<MemberRow name={row.title} detail={caption} stacked>
  {#snippet avatar()}<SharePersonAvatar personKey={row.inviterKey} name={inviterName} hue={keyHue(row.inviterKey)} size={AVATAR_SIZE} />{/snippet}
  {#snippet trailing()}
    {#if unread}<span class="inbox-unread" role="img" aria-label={t("collaboration.inbox.row.unread")}></span>{/if}
    {#if answerable}
      <button type="button" class={["contacts-row-action", trusted && "contacts-row-action-primary"]} disabled={busy} aria-busy={pending === "accept"} onclick={onAccept}>{@render spinner("accept")}{t("collaboration.inbox.row.accept")}</button>
      <button type="button" class="contacts-row-action" disabled={busy} aria-busy={pending === "decline"} onclick={onDecline}>{@render spinner("decline")}{t("collaboration.inbox.row.decline")}</button>
    {:else if leavable}
      <button type="button" class="contacts-row-action" disabled={busy} aria-busy={pending === "leave"} onclick={onLeave}>{@render spinner("leave")}{t("collaboration.inbox.row.leave")}</button>
    {/if}
  {/snippet}
  {#snippet below()}
    {#if trustLine !== null || progress !== null || failure !== null}
      <div class="inbox-row-below">
        {#if trustLine !== null}<p class="text-panel-detail text-muted-foreground" dir="auto">{trustLine}</p>{/if}
        {#if progress !== null}<p class="text-panel-detail text-muted-foreground" role="status">{progress}</p>{/if}
        {#if failure !== null}
          <Notice message={failure.message} onRetry={failure.onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={failure.onDismiss} copy={false} />
        {/if}
      </div>
    {/if}
  {/snippet}
</MemberRow>
