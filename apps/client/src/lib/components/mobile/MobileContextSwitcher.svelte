<script lang="ts">
  import type { Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  let {
    title,
    expanded,
    onclick,
    icon,
    triggerElement = $bindable(null),
  }: {
    /** Name of the current project, channel, or page, read aloud as the button's name. */
    title: string;
    expanded: boolean;
    onclick: (event: MouseEvent) => void;
    icon: Snippet;
    triggerElement?: HTMLButtonElement | null;
  } = $props();

  const { t } = getLocalization();
</script>

<!-- The top bar starts with the open view's context switcher, a round button with the project's icon that opens that
     view's navigator. -->
<button
  bind:this={triggerElement}
  type="button"
  data-mobile-context-switcher
  aria-label={t("mobile.contextSwitcher", title)}
  aria-haspopup="dialog"
  aria-expanded={expanded}
  {onclick}
  class="group flex h-full w-(--mobile-chrome-column) shrink-0 items-center justify-center text-foreground"
>
  <span
    class={cn(
      "grid size-(--mobile-chrome-highlight) place-items-center rounded-full transition-colors group-active:bg-accent/70",
      expanded && "bg-accent",
    )}
  >
    <span class="grid size-5 place-items-center" aria-hidden="true">{@render icon()}</span>
  </span>
</button>
