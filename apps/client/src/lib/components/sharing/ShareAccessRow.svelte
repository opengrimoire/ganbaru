<script lang="ts">
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import MemberRoleChip from "$lib/components/contacts/MemberRoleChip.svelte";
  import { levelForCapabilities, readGrantableLevel, type GrantableAccessLevel } from "$lib/components/contacts/model";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { formatDateLabel } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { UtcTimestamp } from "$lib/chat/contracts";
  import { clampEndsAt, type AccessRow } from "./access-list";
  import { earliestEndDate, endDateToDisplayMs, endDateToTimestamp, timestampToEndDate } from "./end-date";
  import SharePersonAvatar from "./SharePersonAvatar.svelte";
  import type { ShareRequest } from "./sharing-flow";

  /**
   * One person in the access list: avatar, name, a caption saying how they reach the scope, and the controls the
   * viewer may use. Level changes, the end date, and removal live in one menu; nothing here is hover-only.
   */
  let {
    row,
    busy,
    anchoredHere,
    grantableLevels,
    ownAccessEndsAt,
    onRequest,
  }: {
    row: AccessRow;
    /** A change is running, so every control waits. */
    busy: boolean;
    /** Whether this device anchors the scope; ownership transfer needs it. */
    anchoredHere: boolean;
    /** Levels the viewer may grant, never above their own access. */
    grantableLevels: readonly GrantableAccessLevel[];
    /** When the viewer's own access ends; an end date offered here never goes past it. */
    ownAccessEndsAt: UtcTimestamp | null;
    onRequest: (request: ShareRequest) => void;
  } = $props();

  const AVATAR_SIZE = 26;
  const ACTION_PREFIX = "action:";
  const ACTION_REMOVE = `${ACTION_PREFIX}remove`;
  const ACTION_WITHDRAW = `${ACTION_PREFIX}withdraw`;
  const ACTION_TRANSFER = `${ACTION_PREFIX}transfer`;
  const ACTION_END_DATE = `${ACTION_PREFIX}end-date`;
  const ACTION_CLEAR_END_DATE = `${ACTION_PREFIX}clear-end-date`;
  const localization = getLocalization();
  const { t } = localization;
  const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

  let confirmingTransfer = $state(false);
  let editingEndDate = $state(false);
  let endDateDraft = $state("");

  const name = $derived(row.name ?? t("collaboration.share.unknownPerson"));
  const currentLevel = $derived<GrantableAccessLevel | null>(
    row.level === null ? levelForCapabilities(row.capabilities) : readGrantableLevel(row.level),
  );
  const endDate = $derived(row.accessEndsAt === null ? null : timestampToEndDate(row.accessEndsAt, timeZone));
  const endDisplayMs = $derived(endDate === null ? null : endDateToDisplayMs(endDate, timeZone));
  const endLabel = $derived(
    endDisplayMs === null ? null : t("collaboration.share.status.endsOn", formatDateLabel(localization.locale, endDisplayMs, { dateStyle: "medium", timeZone })),
  );
  const latestEndDate = $derived(ownAccessEndsAt === null ? null : timestampToEndDate(ownAccessEndsAt, timeZone));
  const caption = $derived.by(() => {
    if (row.kind === "pending") return t("collaboration.share.status.pending");
    if (row.kind === "invited") return t("collaboration.share.status.invited");
    if (row.kind === "expired") return t("collaboration.share.status.expired");
    if (row.kind === "inherited") {
      return row.parentTitle === null ? t("collaboration.share.status.inherited") : t("collaboration.share.status.inheritedFrom", row.parentTitle);
    }
    if (row.isSelf) return t("collaboration.share.you");
    return null;
  });
  const detail = $derived([caption, row.kind === "expired" ? null : endLabel].filter((part): part is string => part !== null).join(" · ") || null);
  const levelLabel = $derived.by(() => {
    if (row.kind === "owner") return t("collaboration.share.status.owner");
    if (currentLevel !== null) return t(`collaboration.share.level.${currentLevel}`);
    return t("collaboration.share.status.custom");
  });
  const menuOptions = $derived.by(() => {
    const options: { value: string; label: string; summary?: string; disabled?: boolean }[] = [];
    if (row.actions.setLevel) {
      for (const level of grantableLevels) {
        options.push({ value: level, label: t(`collaboration.share.level.${level}`), summary: t(`collaboration.share.level.summary.${level}`) });
      }
    }
    if (row.actions.setEndDate) {
      options.push({ value: ACTION_END_DATE, label: row.accessEndsAt === null ? t("collaboration.share.row.setEndDate") : t("collaboration.share.row.changeEndDate") });
      if (row.accessEndsAt !== null && ownAccessEndsAt === null) options.push({ value: ACTION_CLEAR_END_DATE, label: t("collaboration.share.row.clearEndDate") });
    }
    if (row.actions.transfer) {
      options.push({
        value: ACTION_TRANSFER,
        label: t("collaboration.share.row.transfer"),
        disabled: !anchoredHere,
        summary: anchoredHere ? undefined : t("collaboration.share.anchoredElsewhere"),
      });
    }
    if (row.actions.withdraw) options.push({ value: ACTION_WITHDRAW, label: t("collaboration.share.row.withdraw") });
    if (row.actions.remove) {
      options.push({ value: ACTION_REMOVE, label: row.isSelf ? t("collaboration.share.row.leave") : t("collaboration.share.row.remove") });
    }
    return options;
  });
  const hasMenu = $derived(menuOptions.length > 0);
  const earliest = $derived(earliestEndDate(Date.now(), timeZone));

  function handleChoice(value: string): void {
    if (busy) return;
    if (value === ACTION_REMOVE) {
      onRequest({ kind: "remove", personKey: row.personKey });
    } else if (value === ACTION_WITHDRAW && row.invitationId !== null) {
      onRequest({ kind: "withdraw", invitationId: row.invitationId });
    } else if (value === ACTION_TRANSFER) {
      editingEndDate = false;
      confirmingTransfer = true;
    } else if (value === ACTION_END_DATE) {
      confirmingTransfer = false;
      endDateDraft = endDate ?? earliest;
      editingEndDate = true;
    } else if (value === ACTION_CLEAR_END_DATE) {
      onRequest({ kind: "setEndDate", personKey: row.personKey, capabilities: row.capabilities, accessEndsAt: null });
    } else {
      const level = readGrantableLevel(value);
      if (level !== null && level !== currentLevel) {
        onRequest({ kind: "setLevel", personKey: row.personKey, level, accessEndsAt: clampEndsAt(row.accessEndsAt, ownAccessEndsAt) });
      }
    }
  }

  const draftTimestamp = $derived(endDateToTimestamp(endDateDraft, timeZone));

  function applyEndDate(): void {
    if (draftTimestamp === null || busy) return;
    if (ownAccessEndsAt !== null && clampEndsAt(draftTimestamp, ownAccessEndsAt) !== draftTimestamp) return;
    editingEndDate = false;
    onRequest({ kind: "setEndDate", personKey: row.personKey, capabilities: row.capabilities, accessEndsAt: draftTimestamp });
  }

  function confirmTransfer(): void {
    if (busy || !anchoredHere) return;
    confirmingTransfer = false;
    onRequest({ kind: "transferOwnership", personKey: row.personKey });
  }
</script>

<MemberRow {name} {detail}>
  {#snippet avatar()}<SharePersonAvatar {name} hue={row.hue} size={AVATAR_SIZE} />{/snippet}
  {#snippet trailing()}
    {#if hasMenu}
      <Select
        inline
        appearance="quiet"
        contentAlign="end"
        value={currentLevel ?? ""}
        triggerLabel={row.actions.setLevel && currentLevel !== null ? undefined : levelLabel}
        options={menuOptions}
        ariaLabel={t("collaboration.share.row.menu", name)}
        disabled={busy}
        onChange={handleChoice}
      />
    {:else}
      <MemberRoleChip label={levelLabel} />
    {/if}
  {/snippet}
</MemberRow>
{#if editingEndDate}
  <li class="end-date-editor">
    <CalendarClock size={14} class="shrink-0 text-muted-foreground" aria-hidden="true" />
    <label class="min-w-0 flex-1 text-panel-detail text-muted-foreground" for={`end-date-${row.key}`}>{t("collaboration.share.row.endDateLabel")}</label>
    <input id={`end-date-${row.key}`} class="field end-date-input" type="date" min={earliest} max={latestEndDate ?? undefined} bind:value={endDateDraft} />
    <button type="button" class="menu-item end-date-apply" disabled={draftTimestamp === null || busy || (ownAccessEndsAt !== null && clampEndsAt(draftTimestamp, ownAccessEndsAt) !== draftTimestamp)} onclick={applyEndDate}>{t("collaboration.share.row.applyEndDate")}</button>
    <button type="button" class="menu-item end-date-apply" onclick={() => { editingEndDate = false; }}>{t("common.cancel")}</button>
  </li>
{/if}
{#if confirmingTransfer}
  <li class="end-date-editor">
    <span class="min-w-0 flex-1 text-panel-detail text-muted-foreground">{t("collaboration.share.transfer.question", name)} {t("collaboration.share.transfer.description")}</span>
    <button type="button" class="menu-item end-date-apply" disabled={busy || !anchoredHere} onclick={confirmTransfer}>{t("collaboration.share.transfer.confirm")}</button>
    <button type="button" class="menu-item end-date-apply" onclick={() => { confirmingTransfer = false; }}>{t("common.cancel")}</button>
  </li>
{/if}

<style>
  .end-date-editor { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; padding: 0.125rem 0.375rem 0.375rem 2.2rem; }
  .end-date-input { width: auto; min-width: 8rem; }
  .end-date-apply { width: auto; flex: 0 0 auto; }
</style>
