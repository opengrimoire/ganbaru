<script lang="ts">
  import type { Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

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
    /** Opens the navigator; without it the button only shows the picture, as while the view loads. */
    onclick?: (event: MouseEvent) => void;
    icon: Snippet;
    triggerElement?: HTMLButtonElement | null;
  } = $props();

  const { t } = getLocalization();
</script>

<!-- The top bar starts with the open view's context switcher, a chrome column button with the project's icon that
     opens that view's navigator. -->
<button
  bind:this={triggerElement}
  type="button"
  data-mobile-context-switcher
  aria-label={t("mobile.contextSwitcher", title)}
  aria-haspopup="dialog"
  aria-expanded={expanded}
  {onclick}
  disabled={!onclick}
  class="group flex h-12 w-(--mobile-chrome-column) shrink-0 items-center justify-center text-foreground"
>
  <span class="grid place-items-center transition-opacity *:border-0! group-active:opacity-70" aria-hidden="true">{@render icon()}</span>
</button>
