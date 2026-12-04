<script lang="ts">
  import { tick } from "svelte";
  import type { UtcTimestamp } from "$lib/chat/contracts";
  import MenuSubmenu from "$lib/components/ui/MenuSubmenu.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { CODE_EXPIRY_PRESETS, MAX_CODE_LIFETIME_DAYS, MAX_CODE_LIFETIME_MS, isAllowedCodeExpiry, presetExpiry } from "./code-expiry";
  import EndMomentEditor from "./EndMomentEditor.svelte";
  import { earliestPickableDate, suggestedDateTime } from "./end-date";

  /**
   * The Expires row of an invite code's menu: a submenu with lifetimes from now and a custom date and time up to the
   * longest lifetime, in the shared date editor. The issuing computer keeps the choice within the week the code was
   * signed for, so the code stays the same.
   */
  let {
    expiresAt,
    disabled,
    panel = $bindable(),
    timePanel = $bindable(),
    onChoose,
    onPick,
    onCancel,
  }: {
    /** When the code stops working now. */
    expiresAt: UtcTimestamp;
    disabled: boolean;
    panel?: HTMLDivElement | undefined;
    /** The custom editor's open time list, which the menu counts as inside. */
    timePanel?: HTMLDivElement | undefined;
    /** Makes the code stop working at a preset time and closes the menu; null asks for the longest lifetime. */
    onChoose: (expiresAt: UtcTimestamp | null) => void;
    /** Makes the code stop working at a custom time, keeping the editor open for another pick. */
    onPick: (expiresAt: UtcTimestamp) => void;
    onCancel: () => void;
  } = $props();

  /** How far ahead a custom expiry starts when the code has none ahead to keep. */
  const SUGGESTED_DAYS = 1;
  const { t } = getLocalization();
  const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

  let custom = $state(false);

  /** The code's own expiry while it is still ahead. */
  const editableExpiry = $derived(Date.parse(expiresAt) > Date.now() ? expiresAt : null);

  /** Swaps the lifetimes for the date and time chooser, keeping focus inside the submenu. */
  function showCustom(): void {
    custom = true;
    void tick().then(() => panel?.focus());
  }

  function validate(timestamp: UtcTimestamp): string | null {
    const now = Date.now();
    if (isAllowedCodeExpiry(Date.parse(timestamp), now)) return null;
    return Date.parse(timestamp) <= now
      ? t("collaboration.share.codes.expiryPassed")
      : t("collaboration.share.codes.expiryTooLate", MAX_CODE_LIFETIME_DAYS);
  }
</script>

<MenuSubmenu label={t("collaboration.share.codes.expires")} role="dialog" zClass="z-100" bind:panel>
  {#if custom}
    <EndMomentEditor
      value={editableExpiry}
      suggested={suggestedDateTime(Date.now(), timeZone, SUGGESTED_DAYS)}
      {timeZone}
      timeLabel={t("collaboration.share.codes.expires")}
      minDate={earliestPickableDate(Date.now(), timeZone)}
      maxDate={earliestPickableDate(Date.now() + MAX_CODE_LIFETIME_MS, timeZone)}
      {disabled}
      bind:timePanel
      {validate}
      {onPick}
      {onCancel}
    />
  {:else}
    {#each CODE_EXPIRY_PRESETS as preset (preset)}
      <button type="button" role="menuitem" class="menu-item" {disabled} onclick={() => onChoose(presetExpiry(preset, Date.now()))}>{t(`collaboration.share.codes.expiryPreset.${preset}`)}</button>
    {/each}
    <button type="button" role="menuitem" class="menu-item" onclick={showCustom}>{t("collaboration.share.codes.customExpiry")}</button>
  {/if}
</MenuSubmenu>
