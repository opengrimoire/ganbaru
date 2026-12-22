<script lang="ts">
  import { onMount } from "svelte";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationServer } from "$lib/stores/invitation-server.svelte";

  /** The server this computer's invitations travel through, and the way to set one up. */
  const { t } = getLocalization();
  const server = getInvitationServer();

  const status = $derived.by(() => {
    switch (server.setup.phase) {
      case "exists":
        return server.setup.relayAddress;
      case "loading":
        return t("contacts.server.loading");
      case "loadFailed":
        return t("contacts.server.loadFailed");
      default:
        return t("contacts.server.notSetUp");
    }
  });

  onMount(() => server.follow());
</script>

<SettingsActionRow label={t("contacts.server.label")} description={status} role="status">
  {#snippet actions()}
    {#if server.setup.phase === "loadFailed"}
      <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} onclick={() => void server.read()}>{t("contacts.server.checkAgain")}</button>
    {:else if server.setup.phase !== "exists" && server.setup.phase !== "loading"}
      <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} onclick={() => server.openDialog()}>{t("contacts.server.setUp")}</button>
    {/if}
  {/snippet}
</SettingsActionRow>
