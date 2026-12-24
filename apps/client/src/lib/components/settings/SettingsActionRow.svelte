<!--
  @component
  A Settings row with a label, an optional short description, and its buttons on the side.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { cn } from "$lib/utils";

  let {
    label,
    description,
    actions,
    role,
    icon,
    labelAdornment,
  }: {
    label: string;
    /** Plain text, or a snippet for text with links or several lines. */
    description?: string | Snippet;
    actions?: Snippet;
    /** Announces the text when it changes, for rows that show a live state. */
    role?: "status";
    /** Shown before the label, which then reads as an identity: a name over a smaller, closer detail line. */
    icon?: Snippet;
    /** Shown right after the label, such as a status mark with a tooltip. */
    labelAdornment?: Snippet;
  } = $props();
</script>

<div class="flex items-center justify-between gap-4 px-1 py-1 max-[520px]:flex-col max-[520px]:items-stretch max-[520px]:gap-2">
  <div class="flex min-w-0 flex-1 items-center gap-2.5" {role}>
    {@render icon?.()}
    <div class="min-w-0 flex-1">
      {#if labelAdornment}
        <div class="flex min-w-0 items-center gap-1.5">
          <span class="text-[0.866667rem] wrap-anywhere text-foreground">{label}</span>
          {@render labelAdornment()}
        </div>
      {:else}
        <div class="text-[0.866667rem] wrap-anywhere text-foreground">{label}</div>
      {/if}
      {#if description}
        <div class={cn("wrap-anywhere text-muted-foreground", icon ? "text-[0.733333rem] leading-[1.4]" : "mt-0.5 text-[0.8rem] leading-5")}>
          {#if typeof description === "string"}{description}{:else}{@render description()}{/if}
        </div>
      {/if}
    </div>
  </div>
  {#if actions}
    <div class="flex shrink-0 flex-wrap gap-2 max-[520px]:flex-col">{@render actions()}</div>
  {/if}
</div>
