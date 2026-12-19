<script lang="ts">
  import type { Snippet } from "svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { defaultPaletteStyle } from "$lib/themes/default-palette";
  import { cn } from "$lib/utils";

  /**
   * Paints its children with the default light or dark theme, chosen by the active theme's light or dark label, for
   * onboarding drawings of things outside Ganbaru (another website, a phone's own settings screens) that a user theme's
   * colors should not reach.
   */
  let { class: className = "", children }: { class?: string; children: Snippet } = $props();

  const theme = getTheme();
  const style = $derived(defaultPaletteStyle(theme.current.iconLabel));
</script>

<div class={cn("text-foreground", className)} {style}>
  {@render children()}
</div>
