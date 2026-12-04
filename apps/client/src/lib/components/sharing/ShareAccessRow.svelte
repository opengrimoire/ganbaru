<script lang="ts">
  import { tick } from "svelte";
  import CircleQuestionMark from "@lucide/svelte/icons/circle-question-mark";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import X from "@lucide/svelte/icons/x";
  import { levelForCapabilities, readGrantableLevel, type GrantableAccessLevel } from "$lib/components/contacts/model";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import MemberRoleChip from "$lib/components/contacts/MemberRoleChip.svelte";
  import { addedFullName } from "$lib/contacts/names";
  import Loading from "$lib/components/ui/Loading.svelte";
  import MiniDatePicker from "$lib/components/ui/MiniDatePicker.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { formatDateLabel } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { focusFirstMenuItem, moveMenuFocus } from "$lib/utils/menu-keyboard";
  import { portal } from "$lib/utils/portal";
  import type { UtcTimestamp } from "$lib/chat/contracts";
  import { clampEndsAt, type AccessRow } from "./access-list";
  import { earliestEndDate, endDateToDisplayMs, endDateToTimestamp, timestampToEndDate } from "./end-date";
  import type { RowAction, RowEditor } from "./row-editor";
  import SharePersonAvatar from "./SharePersonAvatar.svelte";

  /**
   * One person in the access list: avatar, name with a one-line caption under it, the level as a quiet picker with a
   * help icon per level, the end date and ownership behind an ellipsis menu, and an X that removes, withdraws, or
   * leaves. The row shows its own change running and its own error, so a failure stays next to the person it is about.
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
    /** Whether this device anchors the scope; ownership transfer needs it. */
    anchoredHere: boolean;
    /** An ownership offer to this person is waiting for their answer. */
    ownershipOffered: boolean;
    /** Another change is running, so the controls wait. */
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
  const localization = getLocalization();
  const { t } = localization;
  const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

  let menuButton = $state<HTMLButtonElement | null>(null);
  let menuElement = $state<HTMLDivElement | null>(null);

  /** An opened menu takes the keyboard on its first row; the Share dialog routes arrows, Home, End, and Escape to it. */
  $effect(() => {
    const menu = menuElement;
    if (menu === null) return;
    focusFirstMenuItem(menu);
    return () => {
      // A menu closed by Escape or a row action leaves focus nowhere; hand it back to the row's button.
      const active = document.activeElement;
      if (active === null || active === document.body || menu.contains(active)) {
        if (menuButton?.isConnected) menuButton.focus({ preventScroll: true });
      }
    };
  });

  const currentLevel = $derived<GrantableAccessLevel | null>(
    row.level === null ? levelForCapabilities(row.capabilities) : readGrantableLevel(row.level),
  );
  const endDate = $derived(row.accessEndsAt === null ? null : timestampToEndDate(row.accessEndsAt, timeZone));
  const earliest = $derived(earliestEndDate(Date.now(), timeZone));

  function dateText(dateOnly: string | null): string | null {
    if (dateOnly === null) return null;
    const ms = endDateToDisplayMs(dateOnly, timeZone);
    return ms === null ? null : formatDateLabel(localization.locale, ms, { dateStyle: "medium", timeZone });
  }

  const caption = $derived.by(() => {
    const parts: string[] = [];
    if (row.kind === "pending") parts.push(t("collaboration.share.status.joining"));
    if (row.kind === "invited") {
      const expires = row.expiresAt === null ? null : formatDateLabel(localization.locale, Date.parse(row.expiresAt), { dateStyle: "medium" });
      parts.push(expires === null ? t("collaboration.share.status.invited") : t("collaboration.share.status.invitedExpires", expires));
    }
    if (row.kind === "expired") parts.push(t("collaboration.share.status.expired"));
    if (row.kind === "inherited") {
      parts.push(row.parentTitle === null ? t("collaboration.share.status.inherited") : t("collaboration.share.status.inheritedFrom", row.parentTitle));
    }
    const ends = row.kind === "expired" ? null : dateText(endDate);
    if (ends !== null) parts.push(t("collaboration.share.status.endsOn", ends));
    if (ownershipOffered) parts.push(t("collaboration.share.status.ownershipOffered"));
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
  const draft = $derived(editor.kind === "endDate" ? editor.draft : "");
  const draftTimestamp = $derived(endDateToTimestamp(draft, timeZone));
  const draftAllowed = $derived(draftTimestamp !== null && (ownAccessEndsAt === null || clampEndsAt(draftTimestamp, ownAccessEndsAt) === draftTimestamp));
  const canClearEndDate = $derived(ownAccessEndsAt === null && (row.accessEndsAt !== null || row.actions.restore));

  function closeMenuThen(action: () => void): void {
    onEditorChange({ kind: "none" });
    action();
  }

  /**
   * Moves through the menu and closes it on Escape where the surrounding surface lets keys reach its controls, such as
   * the project settings dialog. The Share dialog routes these keys itself, so they never arrive here.
   */
  function handleMenuKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onEditorChange({ kind: "none" });
      return;
    }
    if (menuElement !== null && moveMenuFocus(menuElement, event.key)) event.preventDefault();
  }

  function toggleMenu(): void {
    onEditorChange(editor.kind === "menu" ? { kind: "none" } : { kind: "menu" });
  }

  function openEndDate(): void {
    onEditorChange({ kind: "endDate", draft: endDate ?? earliest });
  }

  async function closeEditor(): Promise<void> {
    onEditorChange({ kind: "none" });
    await tick();
    menuButton?.focus();
  }

  function applyEndDate(event: SubmitEvent): void {
    event.preventDefault();
    if (!draftAllowed || disabled || draftTimestamp === null) return;
    onEditorChange({ kind: "none" });
    onAction({ kind: "setEndDate", accessEndsAt: draftTimestamp });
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
    {#if pending}<Loading layout="inline" delay={0} label={t("collaboration.share.loading")} />{/if}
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
      <button bind:this={menuButton} type="button" class="share-row-icon" aria-label={t("collaboration.share.row.actions", displayName)} aria-haspopup="menu" aria-expanded={editor.kind === "menu"} data-share-row-menu-trigger {disabled} onclick={toggleMenu}><Ellipsis size={16} /></button>
      {#if editor.kind === "menu" && menuButton !== null}
        <div
          bind:this={menuElement}
          use:portal={menuButton.closest<HTMLElement>("[data-floating-root]") ?? "body"}
          use:anchoredPopover={{ anchor: menuButton, horizontalAlign: "end", onOutside: () => onEditorChange({ kind: "none" }) }}
          class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden"
          role="menu"
          tabindex="-1"
          aria-label={t("collaboration.share.row.actions", displayName)}
          data-share-row-menu
          data-app-floating-surface
          onkeydown={handleMenuKeydown}
        >
          <div class="surface-floating-body flex min-h-0 flex-col overflow-y-auto">
            {#if row.actions.restore}
              <button type="button" role="menuitem" class="menu-item" onclick={openEndDate}>{t("collaboration.share.row.restore")}</button>
            {/if}
            {#if row.actions.setEndDate}
              <button type="button" role="menuitem" class="menu-item" onclick={openEndDate}>{row.accessEndsAt === null ? t("collaboration.share.row.setEndDate") : t("collaboration.share.row.changeEndDate")}</button>
            {/if}
            {#if row.actions.transfer !== "none"}
              <div class="flex items-center" role="none">
                <button type="button" role="menuitem" class="menu-item min-w-0 flex-1" disabled={transferBlocked} aria-describedby={`transfer-help-${row.key}`} onclick={() => closeMenuThen(() => onAction({ kind: "transfer" }))}>{t("collaboration.share.row.transfer")}</button>
                <span id={`transfer-help-${row.key}`} class="share-row-help" role="img" aria-label={transferHelp} data-app-tooltip={transferHelp}><CircleQuestionMark size={13} strokeWidth={1.8} aria-hidden="true" /></span>
              </div>
            {/if}
          </div>
        </div>
      {/if}
    {/if}
    {#if removeLabel !== null}
      <button type="button" class="share-row-icon" aria-label={removeLabel} data-app-tooltip={removeLabel} {disabled} onclick={() => onAction({ kind: row.actions.withdraw ? "withdraw" : "remove" })}><X size={14} /></button>
    {/if}
  {/snippet}
  {#snippet below()}
    {#if editor.kind === "endDate"}
      <form class="share-row-below share-row-editor" onsubmit={applyEndDate}>
        <span id={`end-date-${row.key}`} class="text-panel-detail text-muted-foreground">
          {t("collaboration.share.row.endDateLabel")}{#if dateText(draft) !== null}: <span class="text-foreground">{dateText(draft)}</span>{/if}
        </span>
        <div class="share-row-date" role="group" aria-labelledby={`end-date-${row.key}`}>
          <MiniDatePicker
            selectedDate={draft === "" ? earliest : draft}
            minDate={earliest}
            small
            highlightToday={false}
            activeHighlight="primary"
            onSelect={(dateStr) => onEditorChange({ kind: "endDate", draft: dateStr })}
            onCancel={() => void closeEditor()}
          />
        </div>
        {#if draft !== "" && !draftAllowed}
          <span class="text-panel-detail text-destructive" role="status">{t("collaboration.share.row.endDateTooLate")}</span>
        {/if}
        <span class="flex items-center gap-1">
          <button type="submit" class="menu-item w-auto" disabled={!draftAllowed || disabled}>{t("collaboration.share.row.applyEndDate")}</button>
          {#if canClearEndDate}
            <button type="button" class="menu-item w-auto" {disabled} onclick={() => { onEditorChange({ kind: "none" }); onAction({ kind: "setEndDate", accessEndsAt: null }); }}>{t("collaboration.share.row.clearEndDate")}</button>
          {/if}
          <button type="button" class="menu-item w-auto" onclick={() => void closeEditor()}>{t("collaboration.share.row.cancelEdit")}</button>
        </span>
      </form>
    {/if}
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
  .share-row-icon:hover:not(:disabled), .share-row-icon[aria-expanded="true"] { background: var(--accent); color: var(--foreground); }
  .share-row-icon:disabled { opacity: 0.4; }
  .share-row-help { display: inline-grid; flex: 0 0 auto; place-items: center; padding-inline: 0.5rem; color: var(--muted-foreground); }
  .share-row-below { padding: 0 0.375rem 0.375rem calc(0.375rem + 26px + 0.6rem); }
  .share-row-editor { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; }
  .share-row-date { width: 100%; max-width: 16rem; }
</style>
