<script lang="ts">
  import { tick } from "svelte";
  import type { UtcTimestamp } from "$lib/chat/contracts";
  import MenuSubmenu from "$lib/components/ui/MenuSubmenu.svelte";
  import { formatDateTime } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { CODE_EXPIRY_PRESETS, MAX_CODE_LIFETIME_DAYS, isAllowedCodeExpiry, presetExpiry } from "./code-expiry";
  import DateTimeChooser from "./DateTimeChooser.svelte";
  import { earliestPickableDate, suggestedDateTime, timestampToDateTime } from "./end-date";

  /**
   * The Expires row of an invite code's menu: a submenu with lifetimes from now and a custom date and time up to the
   * longest lifetime. The expiry is signed into the code, so any choice makes a new code that replaces it.
   */
  let {
    expiresAt,
    disabled,
    panel = $bindable(),
    onChoose,
    onCancel,
  }: {
    /** When the code stops working now. */
    expiresAt: UtcTimestamp;
    disabled: boolean;
    panel?: HTMLDivElement | undefined;
    /** Reissues the code with this expiry; null asks for the longest lifetime. */
    onChoose: (expiresAt: UtcTimestamp | null) => void;
    onCancel: () => void;
  } = $props();

  /** How far ahead the custom chooser starts when the code's own expiry can't be used. */
  const SUGGESTED_DAYS = 1;
  const localization = getLocalization();
  const { t } = localization;
  const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

  let custom = $state(false);

  const expiresText = $derived(formatDateTime(localization.locale, Date.parse(expiresAt), { dateStyle: "medium", timeStyle: "short", timeZone }));

  /** Starts on the code's own expiry while it is still ahead, otherwise a day from now. */
  function initial(): { date: string; time: string } {
    const now = Date.now();
    const own = Date.parse(expiresAt) > now ? timestampToDateTime(expiresAt, timeZone) : null;
    return own ?? suggestedDateTime(now, timeZone, SUGGESTED_DAYS);
  }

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

<MenuSubmenu label={t("collaboration.share.codes.expires")} detail={expiresText} role="dialog" zClass="z-100" bind:panel>
  {#if custom}
    <DateTimeChooser
      label={t("collaboration.share.codes.expires")}
      initial={initial()}
      minDate={earliestPickableDate(Date.now(), timeZone)}
      {timeZone}
      applyLabel={t("collaboration.share.codes.applyExpiry")}
      {disabled}
      {validate}
      onApply={onChoose}
      {onCancel}
    />
  {:else}
    {#each CODE_EXPIRY_PRESETS as preset (preset)}
      <button type="button" role="menuitem" class="menu-item" {disabled} onclick={() => onChoose(presetExpiry(preset, Date.now()))}>{t(`collaboration.share.codes.expiryPreset.${preset}`)}</button>
    {/each}
    <button type="button" role="menuitem" class="menu-item" onclick={showCustom}>{t("collaboration.share.codes.customExpiry")}</button>
  {/if}
</MenuSubmenu>
