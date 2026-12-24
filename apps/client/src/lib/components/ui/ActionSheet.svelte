<!--
  @component
  The phone form of a row or context menu: a bottom sheet titled with the item it acts on, holding `menu-item` rows.
  The backdrop, Back, and Escape close it. A nested choice such as a destination list replaces the rows instead of
  expanding between them: pass the step as the children, its name as the title, and `onBack`. The title then becomes a
  back button, Back and Escape return through it, and the sheet never gets shorter between steps.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import BottomSheet from "./BottomSheet.svelte";

  let {
    title,
    onClose,
    onBack,
    onEscape,
    children,
    class: className = "",
  }: {
    /** Name of the item the actions apply to, shown above them and used as the accessible name. */
    title: string;
    onClose: () => void;
    /** Returns from a nested step to the previous one; the title then reads as a back button. */
    onBack?: () => void;
    /** Takes Escape first, such as to cancel an inline rename; returns whether it did. */
    onEscape?: () => boolean;
    children: Snippet;
    /** Extra classes for the menu body, such as a hook other styles target. */
    class?: string;
  } = $props();

  const { t } = getLocalization();
  let body = $state<HTMLDivElement>();
  const nested = $derived(onBack !== undefined);

  // Each step starts at its top, not where the one it replaced was scrolled to.
  $effect(() => {
    void nested;
    if (body) body.scrollTop = 0;
  });
</script>

<BottomSheet label={title} {onClose} {onBack} {onEscape}>
  <div class="flex min-h-0 grow flex-col">
    {#if onBack}
      <button type="button" class="flex min-w-0 items-center gap-2 px-3 pb-1 pt-1 text-left font-semibold" aria-label={`${t("common.back")}: ${title}`} data-action-sheet-back onclick={onBack}>
        <ChevronLeft class="size-5 shrink-0 text-muted-foreground" aria-hidden="true" />
        <span class="min-w-0 truncate">{title}</span>
      </button>
    {:else}
      <!-- The title starts where the content of the rows below it starts. -->
      <h2 class="truncate px-5 pb-1 pt-1 font-semibold">{title}</h2>
    {/if}
    <div bind:this={body} class={`surface-floating-body flex min-h-0 grow flex-col overflow-y-auto overscroll-contain ${className}`} role="menu" aria-label={title}>
      {@render children()}
    </div>
  </div>
</BottomSheet>
