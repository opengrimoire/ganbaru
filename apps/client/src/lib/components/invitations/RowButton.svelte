<script lang="ts">
  import { SETTINGS_PRIMARY_BUTTON_CLASS, SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import Loading from "$lib/components/ui/Loading.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** One answer of a row in Contacts, with a spinner while it runs. */
  let {
    label,
    primary = false,
    running = false,
    disabled = false,
    onclick,
  }: {
    label: string;
    primary?: boolean;
    running?: boolean;
    disabled?: boolean;
    onclick: () => void;
  } = $props();

  const { t } = getLocalization();
</script>

<button
  type="button"
  class={primary ? SETTINGS_PRIMARY_BUTTON_CLASS : SETTINGS_SECONDARY_BUTTON_CLASS}
  data-row-answer
  disabled={disabled || running}
  aria-busy={running}
  {onclick}
>{#if running}<Loading layout="inline" delay={0} label={t("collaboration.inbox.loading")} />{/if}{label}</button>
