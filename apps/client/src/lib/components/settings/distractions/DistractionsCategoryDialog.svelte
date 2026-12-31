<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { SETTINGS_PRIMARY_BUTTON_CLASS, SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { TOUCH_PICKERS } from "$lib/components/ui/picker-presentation";
  import { parseDistractionsHostsText } from "$lib/api/distractions";
  import {
    distractionsEditProblemMessageKey,
    distractionsListedAppKey,
    withDistractionsListedApp,
    type DistractionsCustomCategory,
    type DistractionsEditProblem,
    type DistractionsListedApp,
  } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { portal } from "$lib/utils/portal";
  import DistractionsAppsPicker from "./DistractionsAppsPicker.svelte";

  /**
   * Creates a category of websites and apps, or edits `category` when it is given. Changes apply only on save, and
   * closing with unsaved changes asks first. A phone edits only the apps, because websites are blocked on computers.
   */
  let {
    category,
    onDelete,
    onClose,
  }: {
    category: DistractionsCustomCategory | null;
    /** Asks to delete the edited category; the caller confirms, deletes, and closes. */
    onDelete: (category: DistractionsCustomCategory) => void;
    onClose: () => void;
  } = $props();

  const distractions = getDistractions();
  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();
  const backdropPress = createBackdropPress();

  const initialName = untrack(() => category?.name ?? "");
  const initialHosts = untrack(() => category?.hosts.map((rule) => rule.host) ?? []);
  const initialApps = untrack(() => category?.apps ?? []);
  const initialAppKeys = new Set(initialApps.map(distractionsListedAppKey));

  let overlay = $state<HTMLDivElement | null>(null);
  let dialog = $state<HTMLDivElement | null>(null);
  let nameInput = $state<HTMLInputElement | null>(null);
  let hostField = $state<HTMLInputElement | null>(null);
  let name = $state(initialName);
  let hostInput = $state("");
  let hosts = $state<string[]>(initialHosts);
  let apps = $state.raw<readonly DistractionsListedApp[]>(initialApps);
  let choosingApps = $state(false);
  let nameError = $state("");
  let hostError = $state("");
  let confirmingDiscard = $state(false);
  /** The native answer the dialog waits for; it takes one request at a time. */
  let pending = $state<"adding" | "saving" | null>(null);
  let destroyed = false;

  const title = $derived(category
    ? t("settings.distractions.shared.edit", category.name)
    : t("settings.distractions.browser.newCategory"));
  const dirty = $derived(
    name.trim() !== initialName
      || hostInput.trim() !== ""
      || hosts.length !== initialHosts.length
      || hosts.some((host) => !initialHosts.includes(host))
      || apps.length !== initialApps.length
      || apps.some((app) => !initialAppKeys.has(distractionsListedAppKey(app))),
  );
  const canSave = $derived(
    pending === null && name.trim() !== "" && (hosts.length > 0 || apps.length > 0 || hostInput.trim() !== ""),
  );

  onDestroy(() => {
    destroyed = true;
  });

  /** Moves the typed websites into the list, newest first so they show under the field. */
  async function addTypedHosts(): Promise<boolean> {
    const submitted = hostInput;
    let typed: string[];
    try {
      typed = await parseDistractionsHostsText(submitted);
    } catch (error) {
      console.warn("Typed websites could not be read", error);
      hostError = t(distractionsEditProblemMessageKey({ kind: "failed" }));
      return false;
    }
    if (typed.length === 0) {
      hostError = t("settings.distractions.browser.invalidDomain");
      return false;
    }
    const added = typed.filter((host) => !hosts.includes(host));
    if (added.length === 0) {
      hostError = t("settings.distractions.browser.duplicateDomain");
      return false;
    }
    hosts = [...added, ...hosts];
    if (hostInput === submitted) hostInput = "";
    hostError = "";
    return true;
  }

  function removeHost(host: string): void {
    hosts = hosts.filter((candidate) => candidate !== host);
    hostError = "";
  }

  /** Saves the category, including a website typed but not added yet. */
  async function save(): Promise<void> {
    if (!canSave) return;
    nameError = "";
    pending = "saving";
    if (hostInput.trim() && !await addTypedHosts()) {
      pending = null;
      return;
    }
    if (destroyed) return;
    const problem = await distractions.saveCustomCategory(category?.id ?? null, name, hosts, apps);
    pending = null;
    if (destroyed) {
      if (problem) distractions.reportEditProblem(problem);
      return;
    }
    if (problem) showProblem(problem);
    else onClose();
  }

  function showProblem(problem: DistractionsEditProblem): void {
    const reason = problem.kind === "refused" ? problem.reason : null;
    if (reason === "invalid-name") nameError = t("settings.distractions.browser.categoryNameRequired");
    else if (reason === "duplicate-name") nameError = t("settings.distractions.browser.differentCategoryName");
    else if (reason === "missing") nameError = t("settings.distractions.browser.categoryMissing");
    else if (reason === "invalid-hosts") hostError = t("settings.distractions.browser.invalidDomain");
    else hostError = t(distractionsEditProblemMessageKey(problem));
  }

  function changeApp(app: DistractionsListedApp, listed: boolean): void {
    apps = withDistractionsListedApp(apps, app, listed);
  }

  /** Where an app runs, told only when the category holds apps of both places. */
  function appPlace(app: DistractionsListedApp): string | null {
    if (apps.every((other) => other.platform === app.platform)) return null;
    return app.platform === "mobile" ? t("settings.distractions.apps.phone") : t("settings.distractions.apps.computer");
  }

  function requestClose(): void {
    if (dirty) confirmingDiscard = true;
    else onClose();
  }

  /** Adds the typed websites and keeps the field focused for the next one. */
  async function addAndContinue(): Promise<void> {
    hostField?.focus();
    if (pending !== null) return;
    pending = "adding";
    await addTypedHosts();
    pending = null;
  }

  /**
   * Enter never closes the dialog from a field: it moves from the name to the websites, then adds each one. With Ctrl
   * or Command it saves. The modal keyboard layer keeps keys from the inputs, so this runs in the dialog's handler.
   */
  function handleFieldEnter(event: KeyboardEvent): void {
    if (event.isComposing || (event.target !== nameInput && event.target !== hostField)) return;
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) void save();
    else if (event.target === nameInput && hostField) hostField.focus();
    else if (hostInput.trim()) void addAndContinue();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (event.key === "Enter") {
      handleFieldEnter(event);
      return;
    }
    if (event.key !== "Escape") return;
    event.preventDefault();
    requestClose();
  }

  onMount(() => {
    const deactivateBack = platformHasCapability(BUILD_PLATFORM_PROFILE, "system.android-back")
      ? mobileBackStack.activate({ handle: requestClose })
      : () => undefined;
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, category ? dialog : nameInput);
    });
    return () => {
      deactivateBack();
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={overlay}
  use:portal
  class="fixed z-90 flex items-center justify-center"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
  onpointerdown={backdropPress.start}
  onclick={(event) => { event.stopPropagation(); if (backdropPress.isClick(event)) requestClose(); }}
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="category-dialog surface-dialog relative z-10 flex w-full max-w-md flex-col overflow-hidden outline-none"
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-labelledby="distractions-category-dialog-title"
    tabindex="-1"
    data-floating-root
    onclick={(event) => event.stopPropagation()}
  >
    <header class="flex items-center justify-between gap-3 px-5 pt-4 pb-1">
      <h2 id="distractions-category-dialog-title" class="truncate text-[1rem] font-semibold">{title}</h2>
      <button type="button" class="dialog-icon-button" aria-label={t("common.close")} onclick={requestClose}><X size={16} /></button>
    </header>

    <div class="flex min-h-0 flex-col gap-2 overflow-y-auto px-5 py-3 text-panel">
      <div class="grid gap-1.5">
        <input
          bind:this={nameInput}
          bind:value={name}
          oninput={() => { nameError = ""; }}
          type="text"
          autocomplete="off"
          spellcheck="false"
          aria-label={t("settings.distractions.browser.categoryName")}
          aria-invalid={nameError !== ""}
          placeholder={t("settings.distractions.browser.categoryName")}
          class="field w-full px-2.5"
        />
        {#if nameError}<span class="text-panel-detail text-destructive" role="alert">{nameError}</span>{/if}
      </div>

      {#if !TOUCH_PICKERS}
        <div class="grid gap-1.5">
          <div class="flex min-w-0 items-center gap-2">
            <input
              bind:this={hostField}
              bind:value={hostInput}
              oninput={() => { hostError = ""; }}
              type="text"
              inputmode="url"
              autocapitalize="none"
              autocomplete="off"
              spellcheck="false"
              aria-label={t("settings.distractions.browser.enterDomain")}
              aria-invalid={hostError !== ""}
              placeholder={t("settings.distractions.browser.enterDomain")}
              class="field min-w-0 flex-1 px-2.5"
            />
            <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} disabled={!hostInput.trim() || pending !== null} onclick={addAndContinue}>
              <Plus size={13} strokeWidth={2.25} />
              {t("settings.distractions.browser.add")}
            </button>
          </div>
          {#if hostError}<span class="text-panel-detail text-destructive" role="alert">{hostError}</span>{/if}
        </div>

        {#if hosts.length > 0}
          <ul class="flex flex-col gap-2">
            {#each hosts as host (host)}
              <li class="flex min-h-(--panel-row-height) min-w-0 items-center gap-2 pl-2.5">
                <span class="min-w-0 flex-1 truncate">{host}</span>
                <button
                  type="button"
                  class="dialog-icon-button"
                  aria-label={t("settings.distractions.shared.remove", host)}
                  data-app-tooltip-disabled="true"
                  onclick={() => removeHost(host)}
                ><X size={14} /></button>
              </li>
            {/each}
          </ul>
        {/if}
      {:else if hostError}
        <span class="text-panel-detail text-destructive" role="alert">{hostError}</span>
      {/if}

      <button
        type="button"
        class="{SETTINGS_SECONDARY_BUTTON_CLASS} w-full"
        aria-haspopup="dialog"
        onclick={() => { choosingApps = true; }}
      >
        <Plus size={13} strokeWidth={2.25} />
        {t("settings.distractions.apps.chooseApps")}
      </button>

      {#if apps.length > 0}
        <ul class="flex flex-col gap-2">
          {#each apps as app (distractionsListedAppKey(app))}
            {@const place = appPlace(app)}
            <li class="flex min-h-(--panel-row-height) min-w-0 items-center gap-2 pl-2.5">
              <span class="min-w-0 flex-1 truncate">{app.name}</span>
              {#if place}<span class="shrink-0 text-panel-detail text-muted-foreground">{place}</span>{/if}
              <button
                type="button"
                class="dialog-icon-button"
                aria-label={t("settings.distractions.shared.remove", app.name)}
                data-app-tooltip-disabled="true"
                onclick={() => changeApp(app, false)}
              ><X size={14} /></button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>

    <footer class="flex flex-wrap justify-end gap-2 px-5 pt-2 pb-4">
      {#if category}
        {@const edited = category}
        <button type="button" class="{SETTINGS_SECONDARY_BUTTON_CLASS} mr-auto" onclick={() => onDelete(edited)}>
          {t("settings.distractions.browser.delete")}
        </button>
      {/if}
      <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} onclick={onClose}>{t("settings.distractions.browser.cancel")}</button>
      <button type="button" class={SETTINGS_PRIMARY_BUTTON_CLASS} disabled={!canSave} onclick={save}>{t("settings.distractions.browser.save")}</button>
    </footer>
  </div>
</div>

{#if choosingApps}
  <DistractionsAppsPicker
    title={t("settings.distractions.apps.chooseApps")}
    chosen={apps}
    root={overlay ?? "body"}
    onChange={changeApp}
    onClose={() => { choosingApps = false; }}
  />
{/if}

{#if confirmingDiscard}
  <ConfirmDialog
    message={t("settings.distractions.browser.discardChanges")}
    confirmLabel={t("settings.distractions.browser.discard")}
    onConfirm={onClose}
    onCancel={() => { confirmingDiscard = false; }}
  />
{/if}

<style>
  .category-dialog { max-height: min(36rem, 100%); }
  .dialog-icon-button { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: 0.375rem; color: var(--muted-foreground); }
  .dialog-icon-button:hover { background: var(--accent); color: var(--foreground); }
  @media (pointer: coarse) { .dialog-icon-button { width: 2.5rem; height: 2.5rem; } }
</style>
