<script lang="ts">
  import { onMount } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import type { ScopeRef } from "$lib/api/collaboration";
  import type { UtcTimestamp } from "$lib/chat/contracts";
  import { DEFAULT_INVITE_LEVEL, readGrantableLevel, type GrantableAccessLevel } from "$lib/components/contacts/model";
  import { clampEndsAt } from "$lib/components/sharing/access-list";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { formatDateLabel } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationCodes } from "$lib/stores/invitation-codes.svelte";
  import { getInvitations } from "$lib/stores/invitations.svelte";
  import { writeTextToClipboard } from "$lib/utils/clipboard";
  import ApprovalRow from "./ApprovalRow.svelte";
  import { approvalsForScope } from "./inbox-model";
  import { sameActionTarget } from "./inbox-flow";

  /**
   * Invites someone who is not a contact yet: creates a code for the scope at a chosen access level, shows it once
   * with a copy action, and lists the people who used a code for this scope and wait for approval. Only the device that
   * anchors the scope issues codes.
   */
  let {
    scope,
    title,
    anchoredHere,
    grantableLevels,
    ownAccessEndsAt,
  }: {
    scope: ScopeRef;
    title: string;
    anchoredHere: boolean;
    grantableLevels: readonly GrantableAccessLevel[];
    ownAccessEndsAt: UtcTimestamp | null;
  } = $props();

  const COPIED_MS = 1_600;
  const localization = getLocalization();
  const { t } = localization;
  const codes = getInvitationCodes();
  const invitations = getInvitations();
  const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

  let level = $state<GrantableAccessLevel>(DEFAULT_INVITE_LEVEL);
  let copied = $state(false);
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;

  const issue = $derived(codes.issueFor(scope));
  const effectiveLevel = $derived(
    grantableLevels.includes(level) ? level : (grantableLevels.includes(DEFAULT_INVITE_LEVEL) ? DEFAULT_INVITE_LEVEL : (grantableLevels[0] ?? level)),
  );
  const levelOptions = $derived(grantableLevels.map((entry) => ({
    value: entry,
    label: t(`collaboration.share.level.${entry}`),
    summary: t(`collaboration.share.level.summary.${entry}`),
  })));
  const approvals = $derived(approvalsForScope(invitations.data?.approvals ?? [], scope.kind, scope.rootKey));
  const failure = $derived(invitations.failure);

  onMount(() => {
    invitations.start();
    return () => {
      if (copiedTimer !== null) clearTimeout(copiedTimer);
    };
  });

  function create(): void {
    codes.issue(scope, title, effectiveLevel, clampEndsAt(null, ownAccessEndsAt));
  }

  async function copy(text: string): Promise<void> {
    try {
      await writeTextToClipboard(text);
    } catch {
      return;
    }
    copied = true;
    if (copiedTimer !== null) clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => { copied = false; }, COPIED_MS);
  }

  function approvalFailure(codeId: string): string | null {
    if (failure === null || failure.action === null) return null;
    return sameActionTarget(failure.action, { kind: "answerCode", codeId, approve: true })
      ? t(`collaboration.share.error.${failure.error.code}`)
      : null;
  }
</script>

<section class="flex flex-col gap-2" aria-label={t("collaboration.code.heading")}>
  <div class="menu-label -mx-2">{t("collaboration.code.heading")}</div>
  {#if !anchoredHere}
    <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.invite.mailboxHint")}</p>
  {:else if issue.phase === "issuing"}
    <Loading label={t("collaboration.code.creating")} />
  {:else if issue.phase === "issued"}
    <div class="flex items-center gap-2">
      <output class="field min-w-0 flex-1 truncate py-0 font-mono select-all" aria-label={t("collaboration.code.heading")}>{issue.code.text}</output>
      <button type="button" class="inline-flex h-(--control-height) shrink-0 items-center gap-1.5 rounded-floating-item border border-border px-3 text-panel-detail font-medium" onclick={() => void copy(issue.code.text)}>
        {#if copied}<Check size={14} />{:else}<Copy size={14} />{/if}
        <span>{copied ? t("collaboration.code.copied") : t("collaboration.code.copy")}</span>
      </button>
    </div>
    <div class="flex items-center justify-between gap-2">
      <p class="text-panel-detail text-muted-foreground">
        {#if issue.code.expiresAt !== null}{t("collaboration.code.validUntil", formatDateLabel(localization.locale, Date.parse(issue.code.expiresAt), { dateStyle: "medium", timeZone }))}{/if}
      </p>
      <button type="button" class="text-panel-detail font-medium text-muted-foreground hover:text-foreground" onclick={() => codes.dismissIssue()}>{t("collaboration.code.done")}</button>
    </div>
  {:else}
    <p class="text-panel-detail text-muted-foreground">{t("collaboration.code.description")}</p>
    {#if issue.phase === "failed"}
      <Notice message={issue.error.code === "no_mailbox" ? t("collaboration.code.noMailbox") : t(`collaboration.share.error.${issue.error.code}`)} onRetry={() => codes.retryIssue()} retryLabel={t("collaboration.inbox.retry")} onDismiss={() => codes.dismissIssue()} copy={false} />
    {/if}
    <div class="flex items-center gap-2">
      <Select value={effectiveLevel} options={levelOptions} ariaLabel={t("collaboration.share.invite.levelLabel")} inline appearance="quiet" contentAlign="end" onChange={(value) => { level = readGrantableLevel(value) ?? effectiveLevel; }} />
      <button type="button" class="inline-flex h-(--control-height) shrink-0 items-center rounded-floating-item bg-primary px-3 text-panel-detail font-medium text-primary-foreground disabled:opacity-40" onclick={create}>
        {t("collaboration.code.create")}
      </button>
    </div>
  {/if}

  {#if approvals.length > 0}
    <div class="menu-label -mx-2">{t("collaboration.code.approvals")}</div>
    <p class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.approvals.description")}</p>
    <ul class="grid divide-y divide-border/60">
      {#each approvals as approval (approval.codeId)}
        <ApprovalRow
          {approval}
          busy={invitations.busy}
          failureText={approvalFailure(approval.codeId)}
          onAnswer={(approve) => invitations.act({ kind: "answerCode", codeId: approval.codeId, approve })}
          onRetry={() => invitations.retry()}
          onDismissFailure={() => invitations.dismissError()}
        />
      {/each}
    </ul>
  {/if}
</section>
