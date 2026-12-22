<script lang="ts">
  import { onMount, tick } from "svelte";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Save from "@lucide/svelte/icons/save";
  import X from "@lucide/svelte/icons/x";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { readChatProviderFiles, saveChatProviderFile } from "$lib/api/chat";
  import type { ProviderFileNote, ProviderFileRead, ProviderInstanceRead } from "$lib/chat/contracts";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { providerDocLink, type ProviderDocKind } from "$lib/chat/provider-families";
  import {
    PROVIDER_FILE_NOTE_LINKS,
    PROVIDER_FILE_NOTE_NAMES,
    providerFileSaves,
    splitProviderFiles,
  } from "$lib/chat/provider-files";
  import { SETTINGS_PRIMARY_BUTTON_CLASS, SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import ProviderFileEditor from "./ProviderFileEditor.svelte";

  /** Edits the user files the CLI of `provider` reads in every folder: its instructions and its settings. */
  let { provider, onClose }: { provider: ProviderInstanceRead; onClose: () => void } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const mobileBackStack = getMobileBackStack();
  const androidSystemBackAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "system.android-back");
  const backdropPress = createBackdropPress();

  let dialog = $state<HTMLDivElement | null>(null);
  let files = $state<ProviderFileRead[]>([]);
  let fileNotes = $state<ProviderFileNote[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  /** Edited file text, keyed by file ID, that the footer saves. */
  let textDrafts = $state<Record<string, string>>({});
  let saving = $state(false);
  let saveError = $state<string | null>(null);

  const instanceId = $derived(provider.configuration.instanceId);
  const pendingSaves = $derived(providerFileSaves(files, textDrafts));
  const dirty = $derived(pendingSaves.length > 0);
  const groups = $derived(splitProviderFiles(files));

  async function loadFiles(): Promise<void> {
    loading = true;
    error = null;
    textDrafts = {};
    saveError = null;
    try {
      const next = await readChatProviderFiles(instanceId);
      files = next.files;
      fileNotes = next.notes;
    } catch (cause: unknown) {
      files = [];
      fileNotes = [];
      error = errorMessage(cause);
    } finally {
      loading = false;
    }
  }

  /** Retries loading the files and rejects when the load fails again. */
  async function retryLoadFiles(): Promise<void> {
    await loadFiles();
    if (error) throw new Error(error);
  }

  function changeText(fileId: string, contents: string): void {
    textDrafts = { ...textDrafts, [fileId]: contents };
    saveError = null;
  }

  /**
   * Saves every edited file, one at a time. A failed save stops the rest and keeps their drafts,
   * while files already written drop theirs.
   */
  async function saveAll(): Promise<void> {
    if (saving || !dirty) return;
    saving = true;
    saveError = null;
    try {
      for (const save of pendingSaves) {
        const saved = await saveChatProviderFile(instanceId, save);
        files = files.map((file) => file.fileId === saved.fileId ? saved : file);
        textDrafts = Object.fromEntries(Object.entries(textDrafts).filter(([fileId]) => fileId !== save.fileId));
      }
    } catch (cause: unknown) {
      saveError = errorMessage(cause);
    } finally {
      saving = false;
    }
  }

  /** Closes the dialog, asking first when that would lose edits. */
  async function requestClose(): Promise<void> {
    if (saving) return;
    if (dirty && !await requestConfirmation({
      message: t("settings.agents.files.discardConfirm"),
      confirmLabel: t("settings.agents.files.discard"),
      danger: true,
    })) return;
    onClose();
  }

  async function openDocs(url: string): Promise<void> {
    try {
      await openUrl(url);
    } catch (cause: unknown) {
      error = errorMessage(cause);
    }
  }

  function docsOpener(kind: ProviderDocKind): (() => void) | undefined {
    const url = providerDocLink(provider.configuration.familyId, kind);
    return url === null ? undefined : () => void openDocs(url);
  }

  function fileNoteMessage(fileNote: ProviderFileNote): string {
    return t(`settings.agents.files.fileNotes.${PROVIDER_FILE_NOTE_NAMES[fileNote.kind]}`, formatList(localization.locale, fileNote.paths));
  }

  function errorMessage(cause: unknown): string {
    return chatErrorMessage(cause, t("chatErrors.actions.settingsAction"));
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (event.key !== "Escape" || dialog?.querySelector("[data-app-floating-surface]")) return;
    event.preventDefault();
    void requestClose();
  }

  onMount(() => {
    void loadFiles();
    const deactivateMobileBack = androidSystemBackAvailable
      ? mobileBackStack.activate({ handle: () => void requestClose() })
      : () => undefined;
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog);
    });
    return () => {
      deactivateMobileBack();
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="fixed z-90 flex items-center justify-center"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
  onpointerdown={backdropPress.start}
  onclick={(event) => { event.stopPropagation(); if (backdropPress.isClick(event)) void requestClose(); }}
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="surface-dialog relative z-10 flex max-h-full w-full max-w-2xl flex-col outline-none"
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-labelledby="global-instructions-title"
    tabindex="-1"
    data-floating-root
    onclick={(event) => event.stopPropagation()}
  >
    <header class="flex items-center justify-between gap-3 px-5 pt-4 pb-1">
      <h2 id="global-instructions-title" class="truncate text-[1rem] font-semibold">{t("settings.agents.files.globalInstructions")}</h2>
      <button type="button" class="dialog-icon-button" aria-label={t("common.close")} onclick={() => void requestClose()}><X size={16} /></button>
    </header>

    <div class="flex min-h-0 flex-col gap-5 overflow-y-auto px-5 py-3 text-panel">
      {#if error}
        <Notice class="px-1 text-[0.8rem]" message={error} onRetry={files.length === 0 ? retryLoadFiles : undefined} />
      {/if}
      {#if loading}
        <Loading layout="fill" class="min-h-24" />
      {:else}
        {#each fileNotes as fileNote (fileNote.kind)}
          <Notice class="px-1 text-[0.8rem]" tone="warning" role="status" copy={false} message={fileNoteMessage(fileNote)}>
            {#snippet actions()}
              <button type="button" class="notice-action-text" onclick={() => void openDocs(PROVIDER_FILE_NOTE_LINKS[fileNote.kind])}>{t("settings.agents.files.fileNoteDocs")}</button>
            {/snippet}
          </Notice>
        {/each}
        <ProviderFileEditor
          files={groups.instructions}
          label={t("settings.agents.files.globalInstructions")}
          docsLabel={t("settings.agents.files.docs.instructions")}
          placeholder={t("settings.agents.files.instructionsPlaceholder")}
          drafts={textDrafts}
          disabled={saving}
          onOpenDocs={docsOpener("instructions")}
          onDraft={changeText}
        />
        <ProviderFileEditor
          files={groups.configuration}
          label={t("settings.agents.files.globalSettings")}
          docsLabel={t("settings.agents.files.docs.settings")}
          placeholder={t("settings.agents.files.configurationPlaceholder")}
          drafts={textDrafts}
          disabled={saving}
          onOpenDocs={docsOpener("settings")}
          onDraft={changeText}
        />
      {/if}
    </div>

    {#if files.length > 0}
      <footer class="flex flex-wrap items-center justify-between gap-2 px-5 pt-2 pb-4">
        <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} disabled={loading || saving} onclick={() => void loadFiles()}>
          <RefreshCw size={14} />
          {dirty ? t("settings.agents.files.discardAndReload") : t("settings.agents.files.reload")}
        </button>
        <div class="ml-auto flex min-w-0 flex-wrap items-center justify-end gap-2">
          {#if saveError}<span class="min-w-0 text-[0.8rem] text-destructive" role="alert">{saveError}</span>{/if}
          <button type="button" class={SETTINGS_PRIMARY_BUTTON_CLASS} disabled={saving || !dirty} onclick={() => void saveAll()}>
            <Save size={14} />
            {saving ? t("settings.agents.files.saving") : t("settings.agents.files.save")}
          </button>
        </div>
      </footer>
    {/if}
  </div>
</div>

<style>
  .dialog-icon-button { display:grid; width:1.75rem; height:1.75rem; flex:0 0 auto; place-items:center; border-radius:0.375rem; color:var(--muted-foreground); }
  .dialog-icon-button:hover { background:var(--accent); color:var(--foreground); }
  @media (pointer: coarse) { .dialog-icon-button { width:2.5rem; height:2.5rem; } }
</style>
