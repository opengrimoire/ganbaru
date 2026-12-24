<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ServerReach } from "$lib/sync/server-setup";
  import ServerChoice from "./ServerChoice.svelte";

  /** Asks where the devices reach a server at home from, which decides the address its setup code names. */
  let {
    value = $bindable(),
    disabled = false,
  }: {
    value: ServerReach;
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();
  const options = $derived<{ id: ServerReach; label: string; points: string[] }[]>([
    { id: "home", label: t("sync.serverSetup.reach.home.label"), points: [t("sync.serverSetup.reach.home.when")] },
    {
      id: "anywhere",
      label: t("sync.serverSetup.reach.anywhere.label"),
      points: [t("sync.serverSetup.reach.anywhere.needs"), t("sync.serverSetup.reach.anywhere.when"), t("sync.serverSetup.reach.anywhere.phones")],
    },
  ]);
</script>

<ServerChoice question={t("sync.serverSetup.reach.question")} {options} bind:value {disabled} />
