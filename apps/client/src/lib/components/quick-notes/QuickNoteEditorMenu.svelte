<!--
  @component
  The Quick notes editor's more actions: a bottom sheet on phones and a menu above its button elsewhere. It names when
  the note was last edited above its actions, which are copying its text, duplicating it, and moving it to Trash.
-->
<script lang="ts">
  import { tick } from "svelte";
  import Copy from "@lucide/svelte/icons/copy";
  import CopyPlus from "@lucide/svelte/icons/copy-plus";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import Trash2 from "@lucide/svelte/icons/trash";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { quickNoteEditedTime } from "$lib/quick-notes/edited-time";
  import { QUICK_NOTE_SHORTCUTS } from "$lib/quick-notes/shortcuts";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { focusFirstMenuItem, moveMenuFocus } from "$lib/utils/menu-keyboard";
  import { portal } from "$lib/utils/portal";

  let {
    updatedAt,
    buttonClass,
    iconClass = "size-4",
    mobileLayout = false,
    disabled = false,
    open = $bindable(false),
    onCopyText,
    onDuplicate,
    onTrash,
  }: {
    /** When the note was last saved, or null while it has not been saved yet. */
    updatedAt: string | null;
    buttonClass: string;
    iconClass?: string;
    mobileLayout?: boolean;
    disabled?: boolean;
    /** Whether the actions show, bindable so the editor leaves Escape and Back to them while they do. */
    open?: boolean;
    /** Copies the text of the note; the row is left out while the note has none. */
    onCopyText?: () => void;
    /** Makes a copy of the note; the row is left out while the note has not been saved. */
    onDuplicate?: () => void;
    onTrash: () => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  let button = $state<HTMLButtonElement | null>(null);
  let menu = $state<HTMLDivElement | null>(null);
  const label = $derived(t("quickNotes.editor.more"));
  const editedTime = $derived(open && updatedAt ? quickNoteEditedTime(localization.locale, updatedAt) : null);

  async function openMenu(): Promise<void> {
    open = true;
    if (mobileLayout) return;
    await tick();
    if (menu) focusFirstMenuItem(menu);
  }

  /** Closes the actions; `refocus` returns focus to the button, as a keyboard dismissal expects. */
  function closeMenu(refocus = false): void {
    open = false;
    if (refocus) void tick().then(() => button?.focus());
  }

  function choose(action: () => void): void {
    closeMenu();
    action();
  }

  $effect(() => {
    if (!open || mobileLayout) return;
    const escape = (event: KeyboardEvent): void => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      closeMenu(true);
    };
    window.addEventListener("keydown", escape, true);
    return () => window.removeEventListener("keydown", escape, true);
  });

  function handleMenuKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab") {
      closeMenu();
      return;
    }
    if (menu && moveMenuFocus(menu, event.key)) event.preventDefault();
  }
</script>

{#snippet rows()}
  {#if editedTime}<p class="px-3 pt-1 pb-1.5 text-panel-detail text-muted-foreground">{t("quickNotes.editor.edited", editedTime)}</p>{/if}
  {#if onCopyText}
    {@const copyText = onCopyText}
    <button type="button" role="menuitem" class="menu-item" onclick={() => choose(copyText)}>
      <Copy strokeWidth={1.5} aria-hidden="true" /><span class="min-w-0 flex-1 truncate">{t("quickNotes.action.copyText")}</span>
    </button>
  {/if}
  {#if onDuplicate}
    {@const duplicate = onDuplicate}
    <button type="button" role="menuitem" class="menu-item" onclick={() => choose(duplicate)}>
      <CopyPlus strokeWidth={1.5} aria-hidden="true" /><span class="min-w-0 flex-1 truncate">{t("quickNotes.action.duplicate")}</span>
    </button>
  {/if}
  <button type="button" role="menuitem" class="menu-item" onclick={() => choose(onTrash)}>
    <Trash2 strokeWidth={1.5} aria-hidden="true" /><span class="min-w-0 flex-1 truncate">{t("quickNotes.action.trash")}</span>
    {#if !mobileLayout}<span class="ms-3 shrink-0 text-panel-detail text-muted-foreground">{formatShortcut(QUICK_NOTE_SHORTCUTS.trashOpenNote)}</span>{/if}
  </button>
{/snippet}

<button
  bind:this={button}
  type="button"
  class={buttonClass}
  {disabled}
  aria-label={label}
  title={label}
  aria-haspopup={mobileLayout ? "dialog" : "menu"}
  aria-expanded={open}
  onclick={() => { if (open) closeMenu(); else void openMenu(); }}
><EllipsisVertical class={iconClass} strokeWidth={1.5} aria-hidden="true" /></button>

{#if open && mobileLayout}
  <BottomSheet {label} onClose={() => closeMenu()}>
    <div class="surface-floating-body flex flex-col" role="menu" aria-label={label}>{@render rows()}</div>
  </BottomSheet>
{:else if open}
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div
    bind:this={menu}
    use:portal
    use:anchoredPopover={{ anchor: button ?? undefined, onOutside: () => closeMenu(), horizontalAlign: "end", preferredSide: "above" }}
    class="surface-floating fixed z-90 flex w-floating-lg flex-col overflow-hidden"
    role="menu"
    aria-label={label}
    data-app-floating-surface
    onkeydown={handleMenuKeydown}
  >
    <div class="surface-floating-body flex flex-col">{@render rows()}</div>
  </div>
{/if}
