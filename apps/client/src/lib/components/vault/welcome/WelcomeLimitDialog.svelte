<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import { onDestroy, untrack } from "svelte";
  import { parseDistractionsHostsText } from "$lib/api/distractions";
  import { getEventColor } from "$lib/calendar/utils";
  import { SETTINGS_PRIMARY_BUTTON_CLASS, SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import DistractionsAppsPicker from "$lib/components/settings/distractions/DistractionsAppsPicker.svelte";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import PickerDialog from "$lib/components/ui/PickerDialog.svelte";
  import { TOUCH_PICKERS } from "$lib/components/ui/picker-presentation";
  import {
    DEFAULT_CATEGORY_LIMIT_MINUTES,
    DISTRACTIONS_APP_PLATFORM_LABEL_KEYS,
    distractionsEditProblemMessageKey,
    distractionsLimitDraft,
    distractionsLimitEntryApps,
    distractionsLimitProblemMessageKey,
    distractionsListedAppKey,
    withDistractionsLimitApp,
    withDistractionsLimitWebsites,
    withoutDistractionsLimitWebsite,
    type DistractionsLimitCategoryOption,
    type DistractionsUsageLimit,
  } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import WelcomeLimitTimeField from "./WelcomeLimitTimeField.svelte";
  import WelcomeLimitTimePicker from "./WelcomeLimitTimePicker.svelte";

  /**
   * Makes a limit out of any categories, apps, and websites, or edits `limit` when it is given. Changes apply only on
   * save, and closing with unsaved changes asks first. A computer shows a dialog, and a phone a sheet without the
   * websites field, because websites are counted on computers.
   */
  let {
    limit,
    categories,
    root = "body",
    onDelete,
    onSaved,
    onClose,
  }: {
    limit: DistractionsUsageLimit | null;
    /** Every category that a limit can count. */
    categories: readonly DistractionsLimitCategoryOption[];
    /** Where the sheet is drawn, for a host that covers the page with a layer of its own. */
    root?: HTMLElement | "body";
    /** Asks to delete the edited limit; the caller confirms, deletes, and closes. */
    onDelete: (limit: DistractionsUsageLimit) => void;
    onSaved: () => void;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  const distractions = getDistractions();
  const theme = getTheme();

  const initial = untrack(() => limit
    ? distractionsLimitDraft(limit)
    : {
      name: "",
      minutesPerDay: DEFAULT_CATEGORY_LIMIT_MINUTES.day,
      minutesPerWeek: DEFAULT_CATEGORY_LIMIT_MINUTES.week,
      entries: [],
      categories: [],
    });
  /** The category that the edited limit belongs to: such a limit keeps the name of that category and always counts it. */
  const ownerCategory = untrack(() => limit?.ownerCategory ?? null);
  let name = $state(initial.name);
  let minutesPerDay = $state<number | null>(initial.minutesPerDay);
  let minutesPerWeek = $state<number | null>(initial.minutesPerWeek);
  let entries = $state.raw(initial.entries);
  let chosenCategories = $state.raw<readonly string[]>(initial.categories);
  let hostInput = $state("");
  let hostError = $state("");
  let saveError = $state("");
  let choosingApps = $state(false);
  let confirmingDiscard = $state(false);
  let saving = $state(false);
  let destroyed = false;

  const title = $derived(limit
    ? t("settings.distractions.shared.edit", limit.name)
    : t("vaultSetup.ownLimits.newLimit"));
  const apps = $derived(distractionsLimitEntryApps(entries));
  const websites = $derived(entries.map((entry) => entry.websiteHost).filter((host) => host !== ""));
  const shownPlaces = $derived(new Set(apps.map((app) => app.platform)).size > 1);
  /** The only category of the limit, which names it when the person does not. */
  const onlyCategory = $derived(entries.length === 0 && chosenCategories.length === 1
    ? categories.find((category) => category.id === chosenCategories[0]) ?? null
    : null);
  const sourceCount = $derived(entries.length + chosenCategories.length);
  const canSave = $derived(
    !saving
      && (minutesPerDay !== null || minutesPerWeek !== null)
      && (sourceCount > 0 || hostInput.trim() !== "")
      && (name.trim() !== "" || sourceCount + (hostInput.trim() ? 1 : 0) === 1),
  );
  const dirty = $derived(
    name.trim() !== initial.name
      || minutesPerDay !== initial.minutesPerDay
      || minutesPerWeek !== initial.minutesPerWeek
      || entries !== initial.entries
      || chosenCategories !== initial.categories
      || hostInput.trim() !== "",
  );

  onDestroy(() => {
    destroyed = true;
  });

  function toggleCategory(id: string): void {
    if (id === ownerCategory) return;
    chosenCategories = chosenCategories.includes(id)
      ? chosenCategories.filter((category) => category !== id)
      : [...chosenCategories, id];
    saveError = "";
  }

  /** Moves the typed websites into the limit; returns whether every one could be read. */
  async function addTypedWebsites(): Promise<boolean> {
    const submitted = hostInput;
    let hosts: string[];
    try {
      hosts = await parseDistractionsHostsText(submitted);
    } catch (error) {
      console.warn("Typed websites could not be read", error);
      hostError = t(distractionsEditProblemMessageKey({ kind: "failed" }));
      return false;
    }
    if (hosts.length === 0) {
      hostError = t("settings.distractions.browser.invalidDomain");
      return false;
    }
    entries = withDistractionsLimitWebsites(entries, hosts);
    if (hostInput === submitted) hostInput = "";
    hostError = "";
    return true;
  }

  /** Saves the limit, including a website typed but not added yet. */
  async function save(): Promise<void> {
    if (!canSave) return;
    saving = true;
    saveError = "";
    if (hostInput.trim() && !await addTypedWebsites()) {
      saving = false;
      return;
    }
    if (destroyed) return;
    const problem = await distractions.saveUsageLimit(limit?.id ?? null, {
      name: name.trim() || (onlyCategory?.name ?? ""),
      minutesPerDay,
      minutesPerWeek,
      entries,
      categories: chosenCategories,
    });
    saving = false;
    if (problem) {
      if (destroyed) distractions.reportEditProblem(problem);
      else saveError = t(distractionsLimitProblemMessageKey(problem));
      return;
    }
    onSaved();
    if (!destroyed) onClose();
  }

  function requestClose(): void {
    if (dirty) confirmingDiscard = true;
    else onClose();
  }

  const HEADING_CLASS = $derived(TOUCH_PICKERS ? "text-sm font-medium" : "text-[0.8rem] font-medium");
</script>

{#snippet source(label: string, place: string | null, onRemove: () => void)}
  <li class={["flex min-w-0 items-center gap-2", TOUCH_PICKERS ? "min-h-12" : "min-h-(--panel-row-height) pl-2.5"]}>
    <span class="min-w-0 flex-1 truncate">{label}</span>
    {#if place}<span class="shrink-0 text-muted-foreground">{place}</span>{/if}
    <button
      type="button"
      class={[
        "flex shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground",
        TOUCH_PICKERS ? "size-11" : "size-7",
      ]}
      aria-label={t("settings.distractions.shared.remove", label)}
      onclick={onRemove}
    ><X size={14} /></button>
  </li>
{/snippet}

{#snippet content()}
  <h2 class={["shrink-0 truncate text-[1rem] font-semibold text-foreground", TOUCH_PICKERS ? "px-5 pt-1 pb-3" : "px-5 pt-4 pb-2"]}>{title}</h2>

  <div
    class={["flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain px-5 py-1 text-foreground", TOUCH_PICKERS ? "gap-5 text-base" : "gap-4 text-panel"]}
    data-sheet-scroll
  >
    {#if ownerCategory === null}
      <input
        bind:value={name}
        oninput={() => { saveError = ""; }}
        type="text"
        autocomplete="off"
        spellcheck="false"
        aria-label={t("settings.distractions.limits.editor.limitName")}
        placeholder={onlyCategory?.name ?? t("settings.distractions.limits.editor.limitName")}
        class="field w-full shrink-0 px-2.5"
      />
    {/if}

    {#if TOUCH_PICKERS}
      <span class={HEADING_CLASS}>{t("vaultSetup.ownLimits.dailyTime")}</span>
      <WelcomeLimitTimePicker
        minutes={minutesPerDay}
        label={t("vaultSetup.ownLimits.dailyTime")}
        optional={minutesPerWeek !== null}
        onChange={(minutes) => { minutesPerDay = minutes; }}
      />
      <span class={HEADING_CLASS}>{t("vaultSetup.ownLimits.weeklyTime")}</span>
      <WelcomeLimitTimePicker
        minutes={minutesPerWeek}
        label={t("vaultSetup.ownLimits.weeklyTime")}
        period="week"
        optional={minutesPerDay !== null}
        onChange={(minutes) => { minutesPerWeek = minutes; }}
      />
    {:else}
      <div class="flex items-center justify-between gap-3">
        <span class={HEADING_CLASS}>{t("vaultSetup.ownLimits.dailyTime")}</span>
        <WelcomeLimitTimeField
          minutes={minutesPerDay}
          label={t("vaultSetup.ownLimits.dailyTime")}
          optional={minutesPerWeek !== null}
          onChange={(minutes) => { minutesPerDay = minutes; }}
        />
      </div>
      <div class="flex items-center justify-between gap-3">
        <span class={HEADING_CLASS}>{t("vaultSetup.ownLimits.weeklyTime")}</span>
        <WelcomeLimitTimeField
          minutes={minutesPerWeek}
          label={t("vaultSetup.ownLimits.weeklyTime")}
          period="week"
          optional={minutesPerDay !== null}
          onChange={(minutes) => { minutesPerWeek = minutes; }}
        />
      </div>
    {/if}

    <div class="flex flex-col gap-2" role="group" aria-label={t("settings.distractions.limits.editor.categories")}>
      <span class={HEADING_CLASS}>{t("settings.distractions.limits.editor.categories")}</span>
      <div class="flex min-w-0 flex-wrap gap-2">
        {#each categories as category (category.id)}
          {@const chosen = chosenCategories.includes(category.id)}
          <button
            type="button"
            aria-pressed={chosen}
            disabled={category.id === ownerCategory}
            onclick={() => toggleCategory(category.id)}
            class={[
              "flex max-w-full items-center gap-2 rounded-full border px-3 disabled:cursor-default",
              TOUCH_PICKERS ? "min-h-10 text-sm" : "min-h-8 text-[0.8rem]",
              chosen
                ? "border-primary bg-primary/10 text-foreground"
                : "border-border text-muted-foreground hover:bg-accent hover:text-foreground",
            ]}
          >
            <span
              class={["size-2 shrink-0 rounded-full", !chosen && "opacity-50"]}
              style:background-color={getEventColor(category.color, theme.current).bg}
              aria-hidden="true"
            ></span>
            <span class="truncate">{category.name}</span>
          </button>
        {/each}
      </div>
    </div>

    <div class="flex flex-col gap-2">
      <span class={HEADING_CLASS}>{t("settings.distractions.limits.editor.linkedSources")}</span>
      {#if !TOUCH_PICKERS}
        <div class="flex min-w-0 items-center gap-2">
          <input
            bind:value={hostInput}
            oninput={() => { hostError = ""; }}
            onkeydown={(event) => {
              if (event.key !== "Enter" || event.isComposing || !hostInput.trim()) return;
              event.preventDefault();
              void addTypedWebsites();
            }}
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
          <button
            type="button"
            class={SETTINGS_SECONDARY_BUTTON_CLASS}
            disabled={!hostInput.trim() || saving}
            onclick={() => void addTypedWebsites()}
          >
            <Plus size={13} strokeWidth={2.25} />
            {t("settings.distractions.browser.add")}
          </button>
        </div>
        {#if hostError}<span class="text-panel-detail text-destructive" role="alert">{hostError}</span>{/if}
      {/if}
      <button
        type="button"
        class={[SETTINGS_SECONDARY_BUTTON_CLASS, "w-full shrink-0", TOUCH_PICKERS && "h-11"]}
        aria-haspopup="dialog"
        onclick={() => { choosingApps = true; }}
      >
        <Plus size={13} strokeWidth={2.25} />
        {t("settings.distractions.apps.chooseApps")}
      </button>
      {#if sourceCount > chosenCategories.length}
        <ul class="flex flex-col">
          {#each apps as app (distractionsListedAppKey(app))}
            {@render source(
              app.name,
              shownPlaces ? t(DISTRACTIONS_APP_PLATFORM_LABEL_KEYS[app.platform]) : null,
              () => { entries = withDistractionsLimitApp(entries, app, false); },
            )}
          {/each}
          {#each websites as host (host)}
            {@render source(host, null, () => { entries = withoutDistractionsLimitWebsite(entries, host); })}
          {/each}
        </ul>
      {/if}
    </div>
  </div>

  <footer class={["flex shrink-0 flex-wrap justify-end gap-2 px-5", TOUCH_PICKERS ? "pt-3 pb-5" : "pt-3 pb-4"]}>
    {#if saveError}<p class="w-full text-[0.866667rem] text-destructive" role="alert">{saveError}</p>{/if}
    {#if limit && ownerCategory === null}
      {@const edited = limit}
      <button
        type="button"
        class={[SETTINGS_SECONDARY_BUTTON_CLASS, TOUCH_PICKERS ? "h-11 flex-1" : "mr-auto"]}
        onclick={() => onDelete(edited)}
      >{t("settings.distractions.browser.delete")}</button>
    {/if}
    {#if !TOUCH_PICKERS}
      <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} onclick={onClose}>{t("settings.distractions.browser.cancel")}</button>
    {/if}
    <button
      type="button"
      class={[SETTINGS_PRIMARY_BUTTON_CLASS, TOUCH_PICKERS && "h-11 flex-1"]}
      disabled={!canSave}
      onclick={() => void save()}
    >{t("settings.distractions.browser.save")}</button>
  </footer>
{/snippet}

{#if TOUCH_PICKERS}
  <BottomSheet label={title} {root} onClose={requestClose}>
    <div class="flex h-[85dvh] max-h-full min-h-0 flex-col">
      {@render content()}
    </div>
  </BottomSheet>
{:else}
  <PickerDialog label={title} layer="panel" class="flex max-w-md flex-col overflow-hidden p-0" onClose={requestClose}>
    {@render content()}
  </PickerDialog>
{/if}

{#if choosingApps}
  <DistractionsAppsPicker
    title={t("settings.distractions.apps.chooseApps")}
    chosen={apps}
    {root}
    onChange={(app, counted) => { entries = withDistractionsLimitApp(entries, app, counted); }}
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
