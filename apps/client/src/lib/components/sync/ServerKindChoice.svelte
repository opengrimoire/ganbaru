<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { SERVER_INSTALL_KINDS, type ServerInstallKind } from "$lib/sync/server-update";
  import ServerChoice from "./ServerChoice.svelte";

  /** Asks what the server runs with, which decides the commands that install it and print its setup code. */
  let { value = $bindable(), disabled = false }: { value: ServerInstallKind; disabled?: boolean } = $props();

  const { t } = getLocalization();
  const options = $derived(
    SERVER_INSTALL_KINDS.map((id) => ({
      id,
      label: t(`sync.serverSetup.kind.${id}.label`),
      points: [t(`sync.serverSetup.kind.${id}.updates`), t(`sync.serverSetup.kind.${id}.needs`)],
    })),
  );
</script>

<ServerChoice question={t("sync.serverSetup.kind.question")} {options} bind:value {disabled} />
