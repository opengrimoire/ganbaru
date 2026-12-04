<script lang="ts">
  import Ticket from "@lucide/svelte/icons/ticket";
  import X from "@lucide/svelte/icons/x";
  import { isRetryableCollaborationError, type CollaborationCapability, type ScopeCode } from "$lib/api/collaboration";
  import { capabilitiesForLevel, levelForCapabilities, readGrantableLevel, type GrantableAccessLevel } from "$lib/components/contacts/model";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { formatDateTime } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { UtcTimestamp } from "$lib/chat/contracts";
  import CodeExpirySubmenu from "./CodeExpirySubmenu.svelte";
  import { rowEditorFor, withRowEditor, type RowEditorState } from "./row-editor";
  import { changeRenewsCode, codeRowKey, shownCodeAccess, type ScopeCodesState } from "./scope-codes";
  import ShareRowMenu from "./ShareRowMenu.svelte";

  /**
   * The invite codes this computer made for the item and nobody has finished joining with, as rows beside the people
   * with access. An unused code shows the access it gives as a level picker that changes it in place, a copy button,
   * and when it expires, with an ellipsis menu whose Expires submenu reissues it with another expiry; a code that waits
   * offers Review. The row's X revokes it, which the parent confirms first. A refused change offers no retry, since the
   * fresh list already shows what became of that code. `heading`, when given, titles the rows. The parent owns which
   * row menu is open, shared with the people rows, so one menu shows at a time.
   */
  let {
    state: codes,
    disabled,
    grantableLevels,
    heading = null,
    editor,
    onEditorChange,
    onRevoke,
    onSetAccess,
    onReissue,
    onRetryChange,
    onRetryList,
    onDismissChange,
    onReview,
  }: {
    state: Extract<ScopeCodesState, { phase: "open" }>;
    disabled: boolean;
    /** Levels the viewer may grant, never above their own access. */
    grantableLevels: readonly GrantableAccessLevel[];
    heading?: string | null;
    editor: RowEditorState;
    onEditorChange: (editor: RowEditorState) => void;
    onRevoke: (code: ScopeCode) => void;
    onSetAccess: (code: ScopeCode, capabilities: readonly CollaborationCapability[]) => void;
    /** Replaces the code with one that expires at `expiresAt`, or after the longest lifetime when null. */
    onReissue: (code: ScopeCode, expiresAt: UtcTimestamp | null) => void;
    /** Runs a failed change again without asking twice. */
    onRetryChange: () => void;
    onRetryList: () => void;
    onDismissChange: () => void;
    /** Opens the Sent invitations, where a code that waits for approval is answered. */
    onReview: () => void;
  } = $props();

  const AVATAR_SIZE = 26;
  const localization = getLocalization();
  const { t } = localization;
  const headingId = $props.id();
  const busy = $derived(disabled || codes.change.kind === "running");
  const levelOptions = $derived(grantableLevels.map((level) => ({
    value: level,
    label: t(`collaboration.share.level.${level}`),
    help: t(`collaboration.share.level.summary.${level}`),
  })));

  /**
   * Says what became of one code: who used it, or until when it still works, after a note when a reissue just made it.
   *
   * @param code The code the row stands for.
   * @returns The row's muted detail.
   */
  function caption(code: ScopeCode): string {
    if (code.state === "redeemed") {
      return code.redeemerName === null ? t("collaboration.share.codes.redeemedUnknown") : t("collaboration.share.codes.redeemed", code.redeemerName);
    }
    const date = formatDateTime(localization.locale, Date.parse(code.expiresAt), { dateStyle: "medium", timeStyle: "short" });
    const unused = t("collaboration.share.codes.unused", date);
    return codes.renewed === code.id ? `${t("collaboration.share.codes.renewed")} · ${unused}` : unused;
  }

  /** The level an unused code's picker shows, or null when it offers a set no level names or the viewer can't grant. */
  function pickerLevel(code: ScopeCode): GrantableAccessLevel | null {
    if (code.state !== "issued") return null;
    const level = levelForCapabilities(shownCodeAccess(codes, code));
    return level !== null && grantableLevels.includes(level) ? level : null;
  }

  let expiryPanel = $state<HTMLDivElement | undefined>();

  function setMenu(code: ScopeCode, open: boolean): void {
    onEditorChange(withRowEditor(codeRowKey(code.id), open ? { kind: "menu" } : { kind: "none" }));
  }

  function reissue(code: ScopeCode, expiresAt: UtcTimestamp | null): void {
    setMenu(code, false);
    if (!busy) onReissue(code, expiresAt);
  }

  function changeLevel(code: ScopeCode, value: string): void {
    const level = readGrantableLevel(value);
    if (level === null || level === pickerLevel(code) || busy) return;
    onSetAccess(code, capabilitiesForLevel(level));
  }
</script>

<section class="flex flex-col gap-1" aria-labelledby={heading === null ? undefined : `${headingId}-heading`} aria-label={heading === null ? t("collaboration.share.codes.heading") : undefined} data-share-codes>
  {#if heading !== null}
    <h3 id={`${headingId}-heading`} class="menu-label -mx-2">{heading}</h3>
  {/if}
  {#if codes.list.kind === "loading"}
    <Loading layout="rows" rows={1} label={t("collaboration.share.loading")} />
  {:else if codes.list.kind === "failed"}
    <Notice
      message={t(`collaboration.share.error.${codes.list.error}`)}
      onRetry={isRetryableCollaborationError(codes.list.error) ? onRetryList : undefined}
      retryLabel={t("collaboration.share.retry")}
      copy={false}
    />
  {:else}
    <ul class="codes-list grid">
      {#each codes.list.codes as code (code.id)}
        {@const running = codes.change.kind === "running" && codes.change.codeId === code.id ? codes.change.action : null}
        {@const failure = codes.change.kind === "failed" && codes.change.codeId === code.id ? codes.change.error : null}
        {@const level = pickerLevel(code)}
        <MemberRow name={t("collaboration.share.codes.name")} detail={caption(code)} stacked>
          {#snippet avatar()}
            <span class="code-tile" style:width={`${AVATAR_SIZE}px`} style:height={`${AVATAR_SIZE}px`} aria-hidden="true"><Ticket size={14} /></span>
          {/snippet}
          {#snippet trailing()}
            {#if code.state === "redeemed"}
              <button type="button" class="row-text-action row-text-action-primary" {disabled} onclick={onReview}>{t("collaboration.share.codes.review")}</button>
            {/if}
            {#if running !== null && running.kind === "setAccess" && running.renew === null}
              <Loading layout="inline" delay={0} label={t("collaboration.share.loading")} />
            {/if}
            {#if level !== null}
              <Select
                class="w-auto"
                inline
                appearance="quiet"
                contentAlign="end"
                value={level}
                options={levelOptions}
                ariaLabel={t("collaboration.share.codes.level")}
                disabled={busy}
                onChange={(value) => changeLevel(code, value)}
              />
            {/if}
            {#if code.text !== null}
              <CopyButton
                text={code.text}
                label={t("collaboration.share.codes.copy")}
                copiedLabel={t("collaboration.share.codes.copied")}
                failedLabel={t("collaboration.share.codes.copyFailed")}
                spinning={running !== null && changeRenewsCode(running)}
              />
            {/if}
            {#if code.state === "issued"}
              <ShareRowMenu
                label={t("collaboration.share.codes.menu")}
                open={rowEditorFor(editor, codeRowKey(code.id)).kind === "menu"}
                disabled={busy}
                inside={[expiryPanel]}
                onOpenChange={(open) => setMenu(code, open)}
              >
                <CodeExpirySubmenu
                  expiresAt={code.expiresAt}
                  disabled={busy}
                  bind:panel={expiryPanel}
                  onChoose={(expiresAt) => reissue(code, expiresAt)}
                  onCancel={() => setMenu(code, false)}
                />
              </ShareRowMenu>
            {/if}
            {#if running !== null && running.kind === "revoke"}
              <Loading layout="inline" delay={0} label={t("collaboration.share.loading")} />
            {:else}
              <button
                type="button"
                class="code-icon"
                aria-label={t("collaboration.share.codes.revoke")}
                data-app-tooltip={t("collaboration.share.codes.revoke")}
                disabled={busy}
                data-share-code-revoke
                onclick={() => onRevoke(code)}
              ><X size={14} /></button>
            {/if}
          {/snippet}
          {#snippet below()}
            {#if failure !== null}
              <div class="code-below">
                <Notice
                  message={t(`collaboration.share.error.${failure}`)}
                  onRetry={isRetryableCollaborationError(failure) ? onRetryChange : undefined}
                  retryLabel={t("collaboration.share.retry")}
                  onDismiss={onDismissChange}
                  copy={false}
                />
              </div>
            {/if}
          {/snippet}
        </MemberRow>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .codes-list:empty { display: none; }
  .code-tile { display: inline-grid; flex: 0 0 auto; place-items: center; border: 1px solid color-mix(in srgb, var(--border) 72%, transparent); border-radius: 9999px; background: var(--muted); color: var(--muted-foreground); }
  .code-icon { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--radius-floating-item); color: var(--muted-foreground); }
  .code-icon:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .code-icon:disabled { opacity: 0.4; }
  .code-below { padding: 0 0.375rem 0.375rem calc(0.375rem + 26px + 0.6rem); }
  @media (pointer: coarse) { .code-icon { width: 2.5rem; height: 2.5rem; } }
</style>
