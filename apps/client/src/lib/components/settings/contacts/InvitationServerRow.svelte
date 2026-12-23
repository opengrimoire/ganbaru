<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import { onMount } from "svelte";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import { stoppedDeliveryHost } from "$lib/components/invitations/mailbox-setup";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationServer } from "$lib/stores/invitation-server.svelte";

  /** The server this computer's invitations travel through, and the way to set one up. */
  const { t } = getLocalization();
  const server = getInvitationServer();

  /** Whether invitations travel through a server. One whose delivery was turned off has to be set up again. */
  const works = $derived(server.setup.phase === "exists" && stoppedDeliveryHost(server.setup) === null);
  const status = $derived.by(() => {
    switch (server.setup.phase) {
      case "exists":
        return works ? server.setup.relayAddress : t("contacts.server.purpose");
      case "loading":
        return t("contacts.server.loading");
      case "loadFailed":
        return t("contacts.server.loadFailed");
      default:
        return t("contacts.server.purpose");
    }
  });

  onMount(() => server.follow());
</script>

<SettingsActionRow label={t("contacts.server.label")} description={status} role="status">
  {#snippet actions()}
    {#if server.setup.phase === "loadFailed"}
      <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} onclick={() => void server.read()}>
        <RefreshCw size={14} strokeWidth={1.8} class="shrink-0" aria-hidden="true" />
        {t("contacts.server.checkAgain")}
      </button>
    {:else if !works && server.setup.phase !== "loading"}
      <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} onclick={() => server.openDialog()}>
        <Plus size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
        {t("contacts.server.setUp")}
      </button>
    {/if}
  {/snippet}
</SettingsActionRow>
