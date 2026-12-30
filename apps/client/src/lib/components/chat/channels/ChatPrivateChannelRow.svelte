<script lang="ts">
  import Switch from "$lib/components/ui/Switch.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** The private switch of a channel, with what it does or why it can't change under its name. */
  let {
    checked,
    hint = null,
    disabled = false,
    onChange,
  }: {
    checked: boolean;
    hint?: string | null;
    disabled?: boolean;
    onChange: (checked: boolean) => void;
  } = $props();

  const { t } = getLocalization();
</script>

<div class="private-option" data-channel-private>
  <span class="grid min-w-0 gap-0.5">
    <span class="text-sm">{t("collaboration.privateChat.privateOption")}</span>
    {#if hint}<span class="private-hint">{hint}</span>{/if}
  </span>
  <Switch {checked} ariaLabel={t("collaboration.privateChat.privateOption")} {disabled} {onChange} />
</div>

<style>
  .private-option { display: flex; min-width: 0; align-items: center; justify-content: space-between; gap: 0.75rem; }
  .private-hint { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); line-height: 1.4; }
</style>
