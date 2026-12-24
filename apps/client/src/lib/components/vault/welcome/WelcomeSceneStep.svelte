<script lang="ts">
  import type { Snippet } from "svelte";
  import { cn } from "$lib/utils";
  import { WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS } from "$lib/vault/welcome-layout";
  import WelcomeStepHeader from "./WelcomeStepHeader.svelte";

  /**
   * A welcome screen built around a scene: the title and text in the same place as on every welcome screen, and the
   * scene filling the room left above the navigation. The screen scrolls when even the text does not fit. With
   * `asideBelow`, the navigation opens with a text action, whose own height already keeps the scene off it.
   */
  let {
    headline,
    body,
    details,
    asideBelow = false,
    children,
  }: { headline: string; body?: string; details?: Snippet; asideBelow?: boolean; children: Snippet } = $props();
</script>

<section class="flex h-full flex-col overflow-x-hidden overflow-y-auto">
  <div class={cn(WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS, "shrink-0")}>
    <WelcomeStepHeader {headline} {body}>{@render details?.()}</WelcomeStepHeader>
  </div>
  <!-- The gap above the scene looks the same as the one under it: the text's last line leaves room under its letters, so
       the scene starts closer to it than it ends above the navigation, while a title alone leaves almost none. -->
  <div class={cn(WELCOME_COLUMN_CLASS, "flex min-h-0 flex-1 flex-col", asideBelow ? "pt-4 pb-2" : body === undefined ? "py-5" : "pt-5 pb-6")}>
    {@render children()}
  </div>
</section>
