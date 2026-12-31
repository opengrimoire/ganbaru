<script lang="ts">
  import type { Component } from "svelte";
  import CircleQuestionMark from "@lucide/svelte/icons/circle-question-mark";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import TapTooltip from "./TapTooltip.svelte";
  import { TAP_EXPLANATION_VISIBLE_MS } from "./tooltip";

  /**
   * The question mark after a term that may be new, or another `icon` after a name with something to say about it. Its
   * tooltip explains it, on hover or, on touch, with a tap.
   */
  let {
    text,
    icon: Icon = CircleQuestionMark,
  }: {
    text: string;
    icon?: Component<{ size?: number; strokeWidth?: number; "aria-hidden"?: "true" }>;
  } = $props();

  const touch = BUILD_PLATFORM_PROFILE.shell === "mobile";
  let button = $state<HTMLButtonElement | null>(null);
  let explained = $state(false);
</script>

{#if touch}
  <!-- The negative margins keep the touch target from making its line taller. -->
  <button
    bind:this={button}
    type="button"
    class="-my-3 -ms-2 inline-grid size-11 shrink-0 place-items-center align-middle text-muted-foreground"
    aria-label={text}
    data-app-tooltip-disabled="true"
    onclick={() => { explained = true; }}
  ><Icon size={16} strokeWidth={1.8} aria-hidden="true" /></button>
  {#if explained && button}
    <TapTooltip anchor={button} {text} visibleMs={TAP_EXPLANATION_VISIBLE_MS} onClose={() => { explained = false; }} />
  {/if}
{:else}
  <span class="ms-1.5 inline-flex shrink-0 align-middle text-muted-foreground" role="img" aria-label={text} data-app-tooltip={text}><Icon size={14} strokeWidth={1.8} aria-hidden="true" /></span>
{/if}
