<script lang="ts">
  import type { ClassValue } from "svelte/elements";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import { getSync } from "$lib/stores/sync.svelte";
  import type { ServerRole } from "$lib/sync/server-update";

  /** Opens the steps that set up a server, or only the ones that print its setup code, above the current dialog. */
  let {
    label,
    roles,
    mode = "setup",
    disabled = false,
    class: className = "",
  }: {
    label: string;
    /** The roles the opener can use, the recommended one first. */
    roles: readonly ServerRole[];
    mode?: "setup" | "code";
    disabled?: boolean;
    class?: ClassValue;
  } = $props();

  const sync = getSync();
  let open = $state(false);
</script>

<button type="button" class={[SETTINGS_SECONDARY_BUTTON_CLASS, className]} {disabled} onclick={() => { open = true; }}>{label}</button>
{#if open}
  {#await import("./ServerSetupDialog.svelte") then { default: ServerSetupDialog }}
    <ServerSetupDialog {roles} {mode} version={sync.status.builds.thisDevice?.appVersion ?? null} onClose={() => { open = false; }} />
  {/await}
{/if}
