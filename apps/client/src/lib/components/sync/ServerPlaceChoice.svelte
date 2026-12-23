<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ServerRole } from "$lib/sync/server-update";
  import ServerChoice from "./ServerChoice.svelte";

  /**
   * Asks where the server runs. The place decides the role: a server the user owns runs as an anchor, and a rented one
   * as a relay, which cannot read the vault.
   */
  let {
    roles,
    value = $bindable(),
    disabled = false,
  }: {
    /** The roles to offer, the recommended one first. */
    roles: readonly ServerRole[];
    value: ServerRole;
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();
  const options = $derived(
    roles.map((id) => ({
      id,
      label: t(`sync.serverSetup.place.${id}.label`),
      points: [
        t(`sync.serverSetup.place.${id}.machine`),
        t(`sync.serverSetup.place.${id}.holds`),
        t(`sync.serverSetup.place.${id}.joining`),
        t(`sync.serverSetup.place.${id}.reach`),
      ],
    })),
  );
</script>

<ServerChoice question={t("sync.serverSetup.place.question")} {options} bind:value {disabled} />
