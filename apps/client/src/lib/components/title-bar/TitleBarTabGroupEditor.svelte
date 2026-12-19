<script lang="ts">
  import { onMount } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import type { EventColor } from "$lib/calendar/types";
  import { getEventColor } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { keepInViewport } from "$lib/utils/keep-in-viewport";
  import { WORKSPACE_TAB_GROUP_COLORS, type WorkspaceTabGroup } from "$lib/workspace-tabs/model";
  import { workspaceTabGroupColorLabel } from "$lib/workspace-tabs/presentation";

  /**
   * Names and colors a tab group, as a browser's group editor does, and ungroups or closes it. Edits apply as they are
   * made; Enter or Escape closes the editor.
   */
  let {
    group,
    anchor,
    onRename,
    onRecolor,
    onUngroup,
    onCloseGroup,
    onDismiss,
  }: {
    group: WorkspaceTabGroup;
    /** The group label the editor opens below, in viewport coordinates. */
    anchor: DOMRect;
    onRename: (title: string) => void;
    onRecolor: (color: EventColor) => void;
    onUngroup: () => void;
    onCloseGroup: () => void;
    onDismiss: () => void;
  } = $props();

  const theme = getTheme();
  const { t } = getLocalization();
  let input: HTMLInputElement | undefined = $state();

  onMount(() => {
    input?.focus();
    input?.select();
  });

  function handleKeydown(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (event.key === "Enter" || event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onDismiss();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="fixed inset-0 z-40"
  onclick={onDismiss}
  oncontextmenu={(event) => { event.preventDefault(); onDismiss(); }}
></div>
<div
  use:keepInViewport
  class="surface-floating fixed z-50 w-floating-sm"
  style:left={`${anchor.left}px`}
  style:top={`${anchor.bottom + 4}px`}
  role="dialog"
  tabindex="-1"
  aria-label={t("titleBar.group.name")}
  onkeydown={handleKeydown}
>
  <div class="surface-floating-body flex flex-col gap-1">
    <input
      bind:this={input}
      value={group.title}
      oninput={(event) => onRename(event.currentTarget.value)}
      type="text"
      aria-label={t("titleBar.group.name")}
      placeholder={t("titleBar.group.name")}
      class="field w-full"
    />
    <div class="flex flex-wrap gap-1 px-1 py-1" role="radiogroup" aria-label={t("titleBar.group.color")}>
      {#each WORKSPACE_TAB_GROUP_COLORS as color (color)}
        {@const entry = getEventColor(color, theme.current)}
        {@const selected = color === group.color}
        <button
          type="button"
          role="radio"
          aria-checked={selected}
          aria-label={workspaceTabGroupColorLabel(color, t)}
          title={workspaceTabGroupColorLabel(color, t)}
          class="flex size-5 items-center justify-center rounded-full"
          style:background-color={entry.bg}
          style:color={entry.text}
          onclick={() => onRecolor(color)}
        >
          {#if selected}<Check size={12} strokeWidth={2.5} aria-hidden="true" />{/if}
        </button>
      {/each}
    </div>
    <div role="separator" class="menu-separator"></div>
    <button type="button" class="menu-item" onclick={onUngroup}>
      <span class="min-w-0 flex-1 truncate">{t("titleBar.group.ungroup")}</span>
    </button>
    <button type="button" class="menu-item" onclick={onCloseGroup}>
      <span class="min-w-0 flex-1 truncate">{t("titleBar.group.closeGroup")}</span>
    </button>
  </div>
</div>
