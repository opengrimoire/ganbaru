<script lang="ts">
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import type { ServerSetupChoice } from "$lib/sync/server-setup";

  /** Opens the steps that set up a server, above the current dialog. */
  let {
    label,
    choice = $bindable(),
  }: {
    label: string;
    /** What the user said about the server, kept while the steps are closed. */
    choice: ServerSetupChoice;
  } = $props();

  let open = $state(false);
</script>

<button
  type="button"
  class={SETTINGS_SECONDARY_BUTTON_CLASS}
  aria-haspopup="dialog"
  onclick={() => { open = true; }}
>{label}</button>
{#if open}
  {#await import("./ServerSetupDialog.svelte") then { default: ServerSetupDialog }}
    <ServerSetupDialog bind:choice onClose={() => { open = false; }} />
  {/await}
{/if}
