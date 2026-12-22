<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { cn } from "$lib/utils";
  import TapTooltip from "./TapTooltip.svelte";

  /**
   * An action that cannot run in this place, which keeps its look and says why: on hover, or on touch with a tap, where
   * nothing hovers and a silent button would seem broken.
   */
  let {
    reason,
    class: className = "",
    children,
    ...attributes
  }: {
    /** Why the action cannot run here, in one sentence. */
    reason: string;
    class?: string;
    children: Snippet;
  } & Omit<HTMLButtonAttributes, "class" | "children" | "type" | "onclick" | "disabled"> = $props();

  const reasonId = $props.id();
  const touch = BUILD_PLATFORM_PROFILE.shell === "mobile";
  let button = $state<HTMLButtonElement | null>(null);
  let explained = $state(false);
</script>

<button
  {...attributes}
  bind:this={button}
  type="button"
  class={cn("cursor-not-allowed opacity-60", className)}
  aria-disabled="true"
  aria-describedby={reasonId}
  data-app-tooltip={touch ? undefined : reason}
  data-app-tooltip-disabled={touch ? "true" : undefined}
  onclick={() => { explained = touch; }}
>{@render children()}</button>
<span id={reasonId} class="sr-only">{reason}</span>
{#if explained && button}
  <TapTooltip anchor={button} text={reason} onClose={() => { explained = false; }} />
{/if}
