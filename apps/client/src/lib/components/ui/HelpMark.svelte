<script lang="ts">
  import CircleQuestionMark from "@lucide/svelte/icons/circle-question-mark";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import TapTooltip from "./TapTooltip.svelte";

  /** The question mark after a term that may be new. Its tooltip explains the term, on hover or, on touch, with a tap. */
  let { text }: { text: string } = $props();

  /** How long a tap shows the explanation, long enough to read a sentence. */
  const TAP_VISIBLE_MS = 8000;
  const touch = BUILD_PLATFORM_PROFILE.shell === "mobile";
  let button = $state<HTMLButtonElement | null>(null);
  let explained = $state(false);
</script>

{#if touch}
  <!-- The negative margins keep the touch target from making its line taller. -->
  <button
    bind:this={button}
    type="button"
    class="-my-3 -ms-2 inline-grid size-11 place-items-center align-middle text-muted-foreground"
    aria-label={text}
    data-app-tooltip-disabled="true"
    onclick={() => { explained = true; }}
  ><CircleQuestionMark size={16} strokeWidth={1.8} aria-hidden="true" /></button>
  {#if explained && button}
    <TapTooltip anchor={button} {text} visibleMs={TAP_VISIBLE_MS} onClose={() => { explained = false; }} />
  {/if}
{:else}
  <span class="ms-1.5 inline-flex align-middle text-muted-foreground" role="img" aria-label={text} data-app-tooltip={text}><CircleQuestionMark size={14} strokeWidth={1.8} aria-hidden="true" /></span>
{/if}
