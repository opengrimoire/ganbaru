<script lang="ts">
  import { onMount } from "svelte";
  import type { EventColor } from "$lib/calendar/types";
  import { getEventColor } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus } from "$lib/modal-focus";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { portal } from "$lib/utils/portal";
  import { WORKSPACE_TAB_GROUP_COLORS } from "$lib/workspace-tabs/model";
  import { workspaceTabGroupColorLabel } from "$lib/workspace-tabs/presentation";

  /**
   * Names and colors a tab group on the phone. The group exists while this shows and takes each change at once, so
   * closing the dialog any way keeps it.
   */
  let {
    heading,
    name,
    color,
    focusName,
    onRename,
    onRecolor,
    onClose,
  }: {
    heading: string;
    /** The name the group shows when the dialog opens, which the first keystroke replaces. */
    name: string;
    color: EventColor;
    /** Whether the name takes the keyboard when the dialog opens. */
    focusName: boolean;
    onRename: (name: string) => void;
    onRecolor: (color: EventColor) => void;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  const theme = getTheme();
  const mobileBackStack = getMobileBackStack();
  let element: HTMLDivElement;
  let input: HTMLInputElement;

  onMount(() => {
    const deactivateBack = mobileBackStack.activate({ handle: () => onClose() });
    // The field keeps the opening name while it is typed over, instead of following the group's stored title.
    input.value = name;
    const deactivateFocus = activateModalFocus(element, focusName ? input : element);
    return () => {
      deactivateBack();
      deactivateFocus();
    };
  });
</script>

<div
  use:portal
  class="fixed z-100 flex items-center justify-center p-4"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height);"
>
  <button type="button" class="surface-backdrop absolute inset-0" tabindex="-1" aria-label={t("common.close")} onclick={onClose}></button>
  <div
    bind:this={element}
    class="surface-dialog relative z-10 max-h-full w-full max-w-sm overflow-y-auto outline-none"
    role="dialog"
    aria-modal="true"
    aria-label={heading}
    tabindex="-1"
  >
    <form class="flex flex-col gap-5 p-5" onsubmit={(event) => { event.preventDefault(); onClose(); }}>
      <h2 class="text-lg font-medium">{heading}</h2>
      <input
        bind:this={input}
        class="field h-11 w-full text-base"
        type="text"
        enterkeyhint="done"
        aria-label={t("titleBar.group.name")}
        onfocus={(event) => event.currentTarget.select()}
        oninput={(event) => onRename(event.currentTarget.value)}
      />
      <div class="mx-auto flex max-w-64 flex-wrap justify-center gap-3" role="radiogroup" aria-label={t("titleBar.group.color")}>
        {#each WORKSPACE_TAB_GROUP_COLORS as choice (choice)}
          <button
            type="button"
            role="radio"
            aria-checked={choice === color}
            aria-label={workspaceTabGroupColorLabel(choice, t)}
            class={["size-10 rounded-full border-2 p-0.75", choice === color ? "border-foreground" : "border-transparent"]}
            onclick={() => onRecolor(choice)}
          >
            <span class="block size-full rounded-full" style:background-color={getEventColor(choice, theme.current).bg}></span>
          </button>
        {/each}
      </div>
      <button type="submit" class="h-11 self-end rounded-full bg-primary px-6 text-sm font-medium text-primary-foreground">{t("common.done")}</button>
    </form>
  </div>
</div>
