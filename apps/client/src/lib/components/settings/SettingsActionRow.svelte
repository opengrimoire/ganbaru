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
  }: {
    label: string;
    description?: string;
    actions?: Snippet;
    /** Announces the text when it changes, for rows that show a live state. */
    role?: "status";
    /** Shown before the label, which then reads as an identity: a medium-weight name over a smaller, closer detail line. */
    icon?: Snippet;
  } = $props();
</script>

<div class="flex items-center justify-between gap-4 px-1 py-1 max-[520px]:flex-col max-[520px]:items-stretch max-[520px]:gap-2">
  <div class="flex min-w-0 flex-1 items-center gap-2.5" {role}>
    {@render icon?.()}
    <div class="min-w-0 flex-1">
      <div class={cn("text-[0.866667rem] wrap-anywhere text-foreground", icon && "font-medium")}>{label}</div>
      {#if description}
        <div class={cn("wrap-anywhere text-muted-foreground", icon ? "text-[0.733333rem] leading-[1.4]" : "mt-0.5 text-[0.8rem] leading-5")}>{description}</div>
      {/if}
    </div>
  </div>
  {#if actions}
    <div class="flex shrink-0 flex-wrap gap-2 max-[520px]:flex-col">{@render actions()}</div>
  {/if}
</div>
