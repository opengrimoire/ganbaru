<script lang="ts">
  import { getInvitationServer } from "$lib/stores/invitation-server.svelte";

  /** Shows the invitation server dialog for every surface of the main window, loading it the first time it opens. */
  const server = getInvitationServer();
</script>

{#if server.dialogOpen}
  {#await import("./InvitationServerDialog.svelte") then { default: InvitationServerDialog }}
    <InvitationServerDialog />
  {/await}
{/if}
