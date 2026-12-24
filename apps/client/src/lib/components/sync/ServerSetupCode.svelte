<script lang="ts">
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** How to print a server's setup code: the address its devices reach it at, which fills in the command to run. */
  let {
    command,
    address = $bindable(),
    disabled = false,
  }: {
    /** The command that prints the code, written for `address`. */
    command: string;
    address: string;
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();
</script>

<p class="text-sm leading-5 text-foreground">{t("sync.serverSetup.steps.setupCode")}</p>
<input
  class="field mt-2 w-full px-3 text-sm"
  type="text"
  dir="ltr"
  autocomplete="off"
  autocapitalize="off"
  spellcheck="false"
  placeholder={t("sync.serverSetup.address")}
  aria-label={t("sync.serverSetup.address")}
  {disabled}
  bind:value={address}
/>
<CommandBox class="mt-2" {command} />
