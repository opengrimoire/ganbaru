<script lang="ts">
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import TapTooltip from "$lib/components/ui/TapTooltip.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";

  /** The mark after a name that cannot be used. Its tooltip says why, on hover or, on touch, with a tap. */
  let { id, message }: { id: string; message: string } = $props();

  const touch = BUILD_PLATFORM_PROFILE.shell === "mobile";
  let button = $state<HTMLButtonElement | null>(null);
  let explained = $state(false);
</script>

{#if touch}
  <!-- The name keeps the focus, since the keyboard leaving would move the page under the tooltip. -->
  <button
    bind:this={button}
    {id}
    type="button"
    class="pointer-events-auto grid size-11 shrink-0 place-items-center text-destructive"
    aria-label={message}
    data-app-tooltip-disabled="true"
    onmousedown={(event) => event.preventDefault()}
    onclick={() => (explained = true)}
  >
    <CircleAlert size={18} strokeWidth={1.8} aria-hidden="true" />
  </button>
  {#if explained && button}
    <TapTooltip anchor={button} text={message} onClose={() => (explained = false)} />
  {/if}
{:else}
  <span {id} class="pointer-events-auto ml-2 inline-flex shrink-0 text-destructive" role="img" aria-label={message} data-app-tooltip={message}>
    <CircleAlert size={16} strokeWidth={1.8} aria-hidden="true" />
  </span>
{/if}
