<script lang="ts">
  import CircleQuestionMark from "@lucide/svelte/icons/circle-question-mark";
  import X from "@lucide/svelte/icons/x";
  import { levelForCapabilities, readGrantableLevel, type GrantableAccessLevel } from "$lib/components/contacts/model";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import MemberRoleChip from "$lib/components/contacts/MemberRoleChip.svelte";
  import { addedFullName } from "$lib/contacts/names";
  import Loading from "$lib/components/ui/Loading.svelte";
  import MenuSubmenu from "$lib/components/ui/MenuSubmenu.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { UtcTimestamp } from "$lib/chat/contracts";
  import { clampEndsAt, type AccessRow } from "./access-list";
  import DateTimeChooser from "./DateTimeChooser.svelte";
  import { earliestPickableDate, formatShortTimestamp, suggestedDateTime, timestampToDateTime } from "./end-date";
  import type { RowAction, RowEditor } from "./row-editor";
  import SharePersonAvatar from "./SharePersonAvatar.svelte";
  import ShareRowMenu from "./ShareRowMenu.svelte";

  /**
   * One person in the access list: avatar, name with a one-line caption under it, the level as a quiet picker with a
   * help icon per level, the end date and ownership behind an ellipsis menu, and an X that removes, withdraws, or
   * leaves. The end date opens as a submenu with a date and time. The row shows its own change running and its own
   * error, so a failure stays next to the person it is about.
   */
  let {
    row,
    displayName,
    fullName = null,
    grantableLevels,
    ownAccessEndsAt,
    anchoredHere,
    ownershipOffered,
    disabled,
    pending,
    failure,
    editor,
    onEditorChange,
    onAction,
  }: {
    row: AccessRow;
    /** The name to show, already resolved for the viewer's own row and for people no source names. */
    displayName: string;
    /** The full name the person shares, shown under the name when it differs. */
    fullName?: string | null;
    /** Levels the viewer may grant, never above their own access. */
    grantableLevels: readonly GrantableAccessLevel[];
    /** When the viewer's own access ends; an end date offered here never goes past it. */
    ownAccessEndsAt: UtcTimestamp | null;
    /** Whether this device anchors the scope; ownership transfer needs it, and a change made elsewhere waits for the anchor. */
    anchoredHere: boolean;
    /** An ownership offer to this person is waiting for their answer. */
    ownershipOffered: boolean;
    /** Another change has been running long enough that the controls show as waiting. */
    disabled: boolean;
    /** This row's change is the one running. */
    pending: boolean;
    /** This row's last change failed. */
    failure: { message: string; onRetry: (() => void) | undefined; onDismiss: () => void } | null;
    editor: RowEditor;
    onEditorChange: (editor: RowEditor) => void;
    onAction: (action: RowAction) => void;
  } = $props();

  const AVATAR_SIZE = 26;
  /** How far ahead a new end date starts. */
  const SUGGESTED_END_DAYS = 7;
  const { t } = getLocalization();
  const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

  let endDatePanel = $state<HTMLDivElement | undefined>();

  const currentLevel = $derived<GrantableAccessLevel | null>(
    row.level === null ? levelForCapabilities(row.capabilities) : readGrantableLevel(row.level),
  );

  /** Writes an end or expiry moment the way every sharing date reads, or null when there is none to show. */
  function momentText(timestamp: UtcTimestamp | null): string | null {
    return timestamp === null ? null : formatShortTimestamp(timestamp, timeZone);
  }

  /**
   * Says that a change asked for here still waits: a removal always, since the row stays until it applies, and a new
   * access only when another computer anchors the item and must be on to apply it.
   */
  function waitingNote(): string | null {
    if (row.waiting === "remove") return t(anchoredHere ? "collaboration.share.status.removing" : "collaboration.share.status.removalWaits");
    if (row.waiting === "access" && !anchoredHere) return t("collaboration.share.status.changeWaits");
    return null;
  }

  const caption = $derived.by(() => {
    const parts: string[] = [];
    if (row.kind === "pending") parts.push(t("collaboration.share.status.joining"));
    if (row.kind === "invited") {
      const expires = momentText(row.expiresAt);
      parts.push(expires === null ? t("collaboration.share.status.invited") : t("collaboration.share.status.invitedExpires", expires));
    }
    if (row.kind === "expired") parts.push(t("collaboration.share.status.expired"));
    if (row.kind === "inherited") {
      parts.push(row.parentTitle === null ? t("collaboration.share.status.inherited") : t("collaboration.share.status.inheritedFrom", row.parentTitle));
    }
    const ends = row.kind === "expired" ? null : momentText(row.accessEndsAt);
    if (ends !== null) parts.push(t("collaboration.share.status.endsOn", ends));
    if (ownershipOffered) parts.push(t("collaboration.share.status.ownershipOffered"));
    const waiting = waitingNote();
    if (waiting !== null) parts.push(waiting);
    return parts.length === 0 ? null : parts.join(" · ");
  });
  const levelLabel = $derived.by(() => {
    if (row.kind === "owner") return t("collaboration.share.status.owner");
    if (currentLevel !== null) return t(`collaboration.share.level.${currentLevel}`);
    return t("collaboration.share.status.custom");
  });
  const levelOptions = $derived(grantableLevels.map((level) => ({
    value: level,
    label: t(`collaboration.share.level.${level}`),
    help: t(`collaboration.share.level.summary.${level}`),
  })));
  const showLevelPicker = $derived(row.actions.setLevel && currentLevel !== null && grantableLevels.includes(currentLevel));
  const hasMenu = $derived(
    row.actions.setEndDate || row.actions.restore || row.actions.transfer !== "none",
  );
  /** Remove, withdraw, and leave take the row's X, as in a channel's member list; null when none applies. */
  const removeLabel = $derived.by(() => {
    if (row.actions.withdraw) return t("collaboration.share.row.withdraw");
    if (!row.actions.remove) return null;
    return row.isSelf ? t("collaboration.share.row.leave") : t("collaboration.share.invite.removePerson", displayName);
  });
  /** Ownership can't be offered from here until the person has Full access, or from another computer. */
  const transferBlocked = $derived(row.actions.transfer === "needsFullAccess" || !anchoredHere);
  /** The transfer item's help: the offer waits for the person's answer, and what to do first when it is blocked. */
  const transferHelp = $derived.by(() => {
    if (row.actions.transfer === "needsFullAccess") return t("collaboration.share.row.transferNeedsFull");
    if (!anchoredHere) return t("collaboration.share.row.transferElsewhere");
    return t("collaboration.share.row.transferHelp");
  });
  const endDateLabel = $derived.by(() => {
    if (row.actions.restore) return t("collaboration.share.row.restore");
    return row.accessEndsAt === null ? t("collaboration.share.row.setEndDate") : t("collaboration.share.row.changeEndDate");
  });
  const canClearEndDate = $derived(ownAccessEndsAt === null && (row.accessEndsAt !== null || row.actions.restore));

  /** Where the end date chooser starts: the current end while it is still ahead, otherwise a week from now. */
  function initialEnd(): { date: string; time: string } {
    const now = Date.now();
    const current = row.accessEndsAt !== null && Date.parse(row.accessEndsAt) > now ? timestampToDateTime(row.accessEndsAt, timeZone) : null;
    return current ?? suggestedDateTime(now, timeZone, SUGGESTED_END_DAYS);
  }

  /** Why an end can't be used: it already passed, or it outlasts the viewer's own access. */
  function validateEnd(timestamp: UtcTimestamp): string | null {
    if (Date.parse(timestamp) <= Date.now()) return t("collaboration.share.row.endDatePassed");
    if (clampEndsAt(timestamp, ownAccessEndsAt) !== timestamp) return t("collaboration.share.row.endDateTooLate");
    return null;
  }

  function closeMenuThen(action: () => void): void {
    onEditorChange({ kind: "none" });
    action();
  }

  function changeLevel(value: string): void {
    const level = readGrantableLevel(value);
    if (level === null || level === currentLevel || disabled) return;
    onAction({ kind: "setLevel", level });
  }
</script>

<MemberRow name={displayName} subtitle={addedFullName([displayName], fullName)} detail={caption} stacked>
  {#snippet avatar()}<SharePersonAvatar personKey={row.personKey} name={displayName} hue={row.hue} isSelf={row.isSelf} size={AVATAR_SIZE} />{/snippet}
  {#snippet trailing()}
    {#if pending}<Loading layout="inline" label={t("collaboration.share.loading")} />{/if}
    {#if showLevelPicker && currentLevel !== null}
      <Select
        class="w-auto"
        inline
        appearance="quiet"
        contentAlign="end"
        value={currentLevel}
        options={levelOptions}
        ariaLabel={t("collaboration.share.row.level", displayName)}
        {disabled}
        onChange={changeLevel}
      />
    {:else if row.kind === "owner"}
      <MemberRoleChip label={levelLabel} />
    {:else}
      <span class="share-row-level">{levelLabel}</span>
    {/if}
    {#if hasMenu}
      <ShareRowMenu
        label={t("collaboration.share.row.actions", displayName)}
        open={editor.kind === "menu"}
        {disabled}
        inside={[endDatePanel]}
        onOpenChange={(open) => onEditorChange(open ? { kind: "menu" } : { kind: "none" })}
      >
        {#if row.actions.restore || row.actions.setEndDate}
          <MenuSubmenu
            label={endDateLabel}
            detail={row.actions.restore ? null : momentText(row.accessEndsAt)}
            role="dialog"
            zClass="z-100"
            bind:panel={endDatePanel}
          >
            <DateTimeChooser
              label={t("collaboration.share.row.endDateLabel")}
              initial={initialEnd()}
              minDate={earliestPickableDate(Date.now(), timeZone)}
              {timeZone}
              applyLabel={t("collaboration.share.row.applyEndDate")}
              {disabled}
              validate={validateEnd}
              onApply={(accessEndsAt) => closeMenuThen(() => onAction({ kind: "setEndDate", accessEndsAt }))}
              onCancel={() => onEditorChange({ kind: "none" })}
            />
            {#if canClearEndDate}
              <button type="button" class="menu-item" {disabled} onclick={() => closeMenuThen(() => onAction({ kind: "setEndDate", accessEndsAt: null }))}>{t("collaboration.share.row.clearEndDate")}</button>
            {/if}
          </MenuSubmenu>
        {/if}
        {#if row.actions.transfer !== "none"}
          <div class="flex items-center" role="none">
            <button type="button" role="menuitem" class="menu-item min-w-0 flex-1" disabled={transferBlocked} aria-describedby={`transfer-help-${row.key}`} onclick={() => closeMenuThen(() => onAction({ kind: "transfer" }))}>{t("collaboration.share.row.transfer")}</button>
            <span id={`transfer-help-${row.key}`} class="share-row-help" role="img" aria-label={transferHelp} data-app-tooltip={transferHelp}><CircleQuestionMark size={13} strokeWidth={1.8} aria-hidden="true" /></span>
          </div>
        {/if}
      </ShareRowMenu>
    {/if}
    {#if removeLabel !== null}
      <button type="button" class="share-row-icon" aria-label={removeLabel} data-app-tooltip={removeLabel} {disabled} onclick={() => onAction({ kind: row.actions.withdraw ? "withdraw" : "remove" })}><X size={14} /></button>
    {/if}
  {/snippet}
  {#snippet below()}
    {#if failure !== null}
      <div class="share-row-below">
        <Notice message={failure.message} onRetry={failure.onRetry} retryLabel={t("collaboration.share.retry")} onDismiss={failure.onDismiss} copy={false} />
      </div>
    {/if}
  {/snippet}
</MemberRow>

<style>
  .share-row-level { flex: 0 0 auto; padding-inline: 0.5rem; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); white-space: nowrap; }
  .share-row-icon { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--radius-floating-item); color: var(--muted-foreground); }
  .share-row-icon:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .share-row-icon:disabled { opacity: 0.4; }
  .share-row-help { display: inline-grid; flex: 0 0 auto; place-items: center; padding-inline: 0.5rem; color: var(--muted-foreground); }
  .share-row-below { padding: 0 0.375rem 0.375rem calc(0.375rem + 26px + 0.6rem); }
</style>
