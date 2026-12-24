<script lang="ts">
  import { onMount } from "svelte";
  import AppWindow from "@lucide/svelte/icons/app-window";
  import Plus from "@lucide/svelte/icons/plus";
  import Ungroup from "@lucide/svelte/icons/ungroup";
  import X from "@lucide/svelte/icons/x";
  import type { EventColor } from "$lib/calendar/types";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { keepInViewport } from "$lib/utils/keep-in-viewport";
  import type { WorkspaceTabGroup } from "$lib/workspace-tabs/model";

  /**
   * Names and colors a tab group and acts on it as a whole, as a browser's group editor does. Edits apply as they are
   * made; Enter in the name or Escape closes the editor.
   */
  let {
    group,
    left,
    canAddTab,
    canMoveToNewWindow,
    onRename,
    onRecolor,
    onNewTab,
    onMoveToNewWindow,
    onUngroup,
    onCloseGroup,
    onDismiss,
  }: {
    group: WorkspaceTabGroup;
    /** Left edge of the group's label, which the editor opens below, in viewport coordinates. */
    left: number;
    canAddTab: boolean;
    canMoveToNewWindow: boolean;
    onRename: (title: string) => void;
    onRecolor: (color: EventColor) => void;
    onNewTab: () => void;
    onMoveToNewWindow: () => void;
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
    // Enter on a color or a row picks it.
    if (event.key === "Escape" || (event.key === "Enter" && event.target === input)) {
      event.preventDefault();
      event.stopPropagation();
      onDismiss();
    }
  }
</script>

{#snippet row(Icon: typeof Plus, label: string, onSelect: () => void, disabled = false)}
  <button type="button" class="menu-item" {disabled} onclick={onSelect}>
    <Icon size={14} strokeWidth={1.5} class="shrink-0 text-muted-foreground" aria-hidden="true" />
    <span class="min-w-0 flex-1 truncate">{label}</span>
  </button>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="fixed inset-0 z-40"
  onclick={onDismiss}
  oncontextmenu={(event) => { event.preventDefault(); onDismiss(); }}
></div>
<div
  use:keepInViewport
  class="surface-floating fixed z-50 w-floating-sm overflow-y-auto"
  style:left={`${left}px`}
  style:top="calc(var(--titlebar-h) + 8px)"
  style:max-height="calc(100dvh - var(--titlebar-h) - 16px)"
  role="dialog"
  tabindex="-1"
  aria-label={t("titleBar.group.name")}
  onkeydown={handleKeydown}
>
  <div class="surface-floating-body flex flex-col">
    <input
      bind:this={input}
      value={group.title}
      oninput={(event) => onRename(event.currentTarget.value)}
      type="text"
      aria-label={t("titleBar.group.name")}
      placeholder={t("titleBar.group.name")}
      class="field w-full"
    />
    <div class="px-1 py-2">
      <ColorSwatchGrid
        selected={group.color}
        theme={theme.current}
        label={t("titleBar.group.color")}
        swatchLabel={(_color, index) => `${t("titleBar.group.color")} ${index + 1}`}
        onSelect={onRecolor}
      />
    </div>
    <div role="separator" class="menu-separator"></div>
    {@render row(Plus, t("titleBar.group.newTab"), onNewTab, !canAddTab)}
    {@render row(AppWindow, t("titleBar.group.moveToNewWindow"), onMoveToNewWindow, !canMoveToNewWindow)}
    {@render row(X, t("titleBar.group.closeGroup"), onCloseGroup)}
    <div role="separator" class="menu-separator"></div>
    {@render row(Ungroup, t("titleBar.group.ungroup"), onUngroup)}
  </div>
</div>
