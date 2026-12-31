<!--
  @component
  The button that transcribes a voice recording. It first asks which language the recording speaks: in a bottom sheet
  on phones and in a menu above the button elsewhere.
-->
<script lang="ts">
  import Captions from "@lucide/svelte/icons/captions";
  import Check from "@lucide/svelte/icons/check";
  import { tick } from "svelte";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import { DICTATION_LANGUAGES, DICTATION_LANGUAGE_NAMES, type DictationLanguage } from "$lib/dictation/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalKeyboardLayer } from "$lib/modal-focus";
  import { getDictation } from "$lib/stores/dictation.svelte";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { focusFirstMenuItem, moveMenuFocus } from "$lib/utils/menu-keyboard";
  import { portal } from "$lib/utils/portal";

  let {
    buttonClass,
    mobileLayout = false,
    onChoose,
  }: {
    buttonClass: string;
    mobileLayout?: boolean;
    onChoose: (language: DictationLanguage) => void;
  } = $props();

  const { t } = getLocalization();
  const dictation = getDictation();
  const menuLabel = $derived(t("quickNotes.recordings.spokenLanguage"));
  let open = $state(false);
  let button = $state<HTMLButtonElement | null>(null);
  let menu = $state<HTMLDivElement | null>(null);

  async function openMenu(): Promise<void> {
    open = true;
    if (mobileLayout) return;
    await tick();
    if (menu) focusFirstMenuItem(menu);
  }

  /** Closes the languages; `refocus` returns focus to the button, as a keyboard dismissal expects. */
  function closeMenu(refocus = false): void {
    open = false;
    if (refocus) void tick().then(() => button?.focus());
  }

  function choose(language: DictationLanguage): void {
    closeMenu();
    void dictation.chooseLanguage(language);
    onChoose(language);
  }

  // The menu owns the keys while it shows, so the note behind it neither closes nor runs its shortcuts.
  $effect(() => {
    if (!open || mobileLayout) return;
    return activateModalKeyboardLayer((event) => {
      if (event.key === "Escape" || event.key === "Tab") {
        event.preventDefault();
        closeMenu(true);
      } else if (menu && moveMenuFocus(menu, event.key)) event.preventDefault();
    });
  });
</script>

{#snippet rows()}
  <p class="px-3 pt-1 pb-1.5 text-panel-detail text-muted-foreground">{menuLabel}</p>
  {#each DICTATION_LANGUAGES as language (language)}
    <button type="button" role="menuitemradio" aria-checked={dictation.language === language} class="menu-item" onclick={() => choose(language)}>
      <span class="min-w-0 flex-1 truncate" lang={language}>{DICTATION_LANGUAGE_NAMES[language]}</span>
      {#if dictation.language === language}<Check strokeWidth={1.5} aria-hidden="true" />{/if}
    </button>
  {/each}
{/snippet}

<button
  bind:this={button}
  type="button"
  class={buttonClass}
  aria-label={t("quickNotes.recordings.transcribe")}
  title={t("quickNotes.recordings.transcribe")}
  aria-haspopup={mobileLayout ? "dialog" : "menu"}
  aria-expanded={open}
  onclick={() => { if (open) closeMenu(); else void openMenu(); }}
><Captions class="size-5" strokeWidth={1.5} aria-hidden="true" /></button>

{#if open && mobileLayout}
  <BottomSheet label={menuLabel} onClose={() => closeMenu()}>
    <div class="surface-floating-body flex flex-col" role="menu" aria-label={menuLabel}>{@render rows()}</div>
  </BottomSheet>
{:else if open}
  <div
    bind:this={menu}
    use:portal
    use:anchoredPopover={{ anchor: button ?? undefined, onOutside: () => closeMenu(), horizontalAlign: "end", preferredSide: "above" }}
    class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={menuLabel}
    data-app-floating-surface
  >
    <div class="surface-floating-body flex flex-col">{@render rows()}</div>
  </div>
{/if}
