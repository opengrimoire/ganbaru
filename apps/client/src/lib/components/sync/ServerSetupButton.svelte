<script lang="ts">
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import { getSync } from "$lib/stores/sync.svelte";
  import type { ServerSetupChoice } from "$lib/sync/server-setup";
  import type { ServerSetupMode } from "./ServerSetupDialog.svelte";

  /**
   * Opens the screen that installs a server or prints its setup code, above the current dialog. `inline` writes the
   * action into the sentence around it.
   */
  let {
    label,
    mode = "setup",
    choice = $bindable(),
    inline = false,
    disabled = false,
  }: {
    label: string;
    mode?: ServerSetupMode;
    /** What the user said about the server, which openers of the same server share. */
    choice: ServerSetupChoice;
    inline?: boolean;
    disabled?: boolean;
  } = $props();

  /** The padding enlarges the touch target. A button is laid out as an inline block, so the matching negative margin keeps the line height. */
  const INLINE_CLASS = "rounded-sm text-start font-medium text-foreground underline decoration-primary decoration-2 underline-offset-4 hover:text-primary disabled:pointer-events-none disabled:opacity-55 pointer-coarse:-my-2 pointer-coarse:py-2";

  const sync = getSync();
  let open = $state(false);
</script>

<button
  type="button"
  class={inline ? INLINE_CLASS : SETTINGS_SECONDARY_BUTTON_CLASS}
  aria-haspopup="dialog"
  {disabled}
  onclick={() => { open = true; }}
>{label}</button>
{#if open}
  {#await import("./ServerSetupDialog.svelte") then { default: ServerSetupDialog }}
    <ServerSetupDialog {mode} bind:choice version={sync.status.builds.thisDevice?.appVersion ?? null} onClose={() => { open = false; }} />
  {/await}
{/if}
