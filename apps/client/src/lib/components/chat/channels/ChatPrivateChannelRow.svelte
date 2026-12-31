<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** The private switch of a channel, with what it does or why it can't change under its name. */
  let {
    checked,
    hint = null,
    disabled = false,
    busy = false,
    onChange,
  }: {
    checked: boolean;
    hint?: string | null;
    disabled?: boolean;
    /** Whether a change of the switch runs, which shows beside it. */
    busy?: boolean;
    onChange: (checked: boolean) => void;
  } = $props();

  const { t } = getLocalization();
</script>

<div class="private-option" data-channel-private>
  <span class="grid min-w-0 gap-0.5">
    <span class="text-sm">{t("collaboration.privateChat.privateOption")}</span>
    {#if hint}<span class="private-hint">{hint}</span>{/if}
  </span>
  <span class="flex shrink-0 items-center gap-2" aria-busy={busy}>
    {#if busy}<LoaderCircle size={14} class="animate-spin text-muted-foreground" />{/if}
    <Switch {checked} ariaLabel={t("collaboration.privateChat.privateOption")} {disabled} {onChange} />
  </span>
</div>

<style>
  .private-option { display: flex; min-width: 0; align-items: center; justify-content: space-between; gap: 0.75rem; }
  .private-hint { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); line-height: 1.4; }
</style>
