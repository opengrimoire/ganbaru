<script lang="ts">
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatDateLabel } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { canAnswer, canLeave, type InvitationProgress, type InvitationRow } from "./inbox-model";

  /**
   * One received invitation: who sent it, what it opens and at which access, and what the person can do now. A join
   * shows its progress, a leave asks for a confirmation inside the row, and a failed answer shows here with its retry.
   */
  let {
    row,
    busy,
    failureText = null,
    onAccept,
    onDecline,
    onLeave,
    onRetry,
    onDismissFailure,
  }: {
    row: InvitationRow;
    /** An answer is running, and other answers wait. */
    busy: boolean;
    failureText?: string | null;
    onAccept: () => void;
    onDecline: () => void;
    onLeave: () => void;
    onRetry?: () => void;
    onDismissFailure?: () => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  let confirmingLeave = $state(false);

  const inviter = $derived(row.inviterName === null ? t("collaboration.inbox.row.fromUnknown") : t("collaboration.inbox.row.from", row.inviterName));
  const kind = $derived(row.scopeKind === null ? null : t(`collaboration.inbox.scopeKind.${row.scopeKind}`));
  const access = $derived(row.level === null ? t("collaboration.inbox.row.customAccess") : t(`collaboration.share.level.${row.level}`));
  const expires = $derived(t("collaboration.inbox.row.expires", formatDateLabel(localization.locale, Date.parse(row.expiresAt), { dateStyle: "medium", timeZone })));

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
        return t(`collaboration.inbox.progress.${progress.end}`);
    }
  }

  const progress = $derived(progressText(row.progress));
  const answerable = $derived(canAnswer(row));
  const leavable = $derived(canLeave(row));
</script>

<li class="flex flex-col gap-2 py-2">
  <div class="min-w-0">
    <p class="truncate text-panel font-medium" dir="auto">{row.title}</p>
    <p class="truncate text-panel-detail text-muted-foreground" dir="auto">{inviter}</p>
    <p class="text-panel-detail text-muted-foreground">
      {#if kind !== null}{kind}, {/if}{access}{#if answerable}, {expires}{/if}{#if row.held}, {t("collaboration.inbox.row.held")}{/if}
    </p>
    {#if progress !== null}<p class="text-panel-detail text-muted-foreground" role="status">{progress}</p>{/if}
  </div>
  {#if failureText !== null}
    <Notice message={failureText} {onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={onDismissFailure} copy={false} />
  {/if}
  {#if answerable}
    <div class="flex flex-wrap gap-2">
      <button type="button" class="inline-flex h-(--control-height) items-center rounded-floating-item bg-primary px-3 text-panel-detail font-medium text-primary-foreground disabled:opacity-40" disabled={busy} onclick={onAccept}>{t("collaboration.inbox.row.accept")}</button>
      <button type="button" class="inline-flex h-(--control-height) items-center rounded-floating-item border border-border px-3 text-panel-detail font-medium disabled:opacity-40" disabled={busy} onclick={onDecline}>{t("collaboration.inbox.row.decline")}</button>
    </div>
  {:else if leavable}
    {#if confirmingLeave}
      <div class="flex flex-wrap items-center gap-2">
        <span class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.row.confirmLeave")}</span>
        <button type="button" class="inline-flex h-(--control-height) items-center rounded-floating-item bg-destructive px-3 text-panel-detail font-medium text-destructive-foreground disabled:opacity-40" disabled={busy} onclick={() => { confirmingLeave = false; onLeave(); }}>{t("collaboration.inbox.row.leave")}</button>
        <button type="button" class="inline-flex h-(--control-height) items-center rounded-floating-item border border-border px-3 text-panel-detail font-medium" onclick={() => { confirmingLeave = false; }}>{t("collaboration.inbox.row.keep")}</button>
      </div>
    {:else}
      <div>
        <button type="button" class="inline-flex h-(--control-height) items-center rounded-floating-item border border-border px-3 text-panel-detail font-medium disabled:opacity-40" disabled={busy} onclick={() => { confirmingLeave = true; }}>{t("collaboration.inbox.row.leave")}</button>
      </div>
    {/if}
  {/if}
</li>
