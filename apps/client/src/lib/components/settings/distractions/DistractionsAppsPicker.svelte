<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { SETTINGS_PRIMARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import PickerDialog from "$lib/components/ui/PickerDialog.svelte";
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import { TOUCH_PICKERS } from "$lib/components/ui/picker-presentation";
  import {
    desktopAppChoices,
    distractionsAppPickerRows,
    distractionsCategoryLabelKey,
    distractionsListedAppFrom,
    distractionsListedAppKey,
    phoneAppChoices,
    type DistractionsAppPlatform,
    type DistractionsListedApp,
  } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { OPENING_MAY_FOCUS_TEXT } from "$lib/mobile/keyboard";
  import { createDesktopApps } from "$lib/stores/desktop-apps.svelte";
  import { createPhoneApps } from "$lib/stores/phone-apps.svelte";
  import { cn } from "$lib/utils";

  /**
   * Chooses several apps at once, each tap applied through `onChange`. Desktop shows a dialog with the apps of the
   * phones in sync and of this computer apart, and a phone shows its own apps in a sheet.
   */
  let {
    title,
    chosen,
    platform,
    root = "body",
    onChange,
    onClose,
  }: {
    title: string;
    chosen: readonly DistractionsListedApp[];
    /** Offers the apps of one platform only. */
    platform?: DistractionsAppPlatform;
    /** Where the sheet is drawn, for a host that covers the page with a layer of its own. */
    root?: HTMLElement | "body";
    onChange: (app: DistractionsListedApp, chosen: boolean) => void;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  const phoneApps = createPhoneApps();
  const desktopApps = createDesktopApps();
  const PLATFORM_LABEL_KEYS = {
    mobile: "settings.distractions.apps.phone",
    desktop: "settings.distractions.apps.computer",
  } as const satisfies Record<DistractionsAppPlatform, string>;

  const initiallyChosen = untrack(() => [...chosen]);
  let query = $state("");
  /** The platform the person picked, or `null` while the first one with apps shows. */
  let pickedPlatform = $state<DistractionsAppPlatform | null>(null);

  const platforms = $derived<DistractionsAppPlatform[]>(platform
    ? [platform]
    : [
        ...(phoneApps.unavailable ? [] : ["mobile" as const]),
        ...(desktopApps.supported ? ["desktop" as const] : []),
      ]);
  const activePlatform = $derived(
    pickedPlatform && platforms.includes(pickedPlatform) ? pickedPlatform : platforms[0] ?? "mobile",
  );
  const source = $derived(activePlatform === "mobile" ? phoneApps : desktopApps);
  const choices = $derived(
    activePlatform === "mobile" ? phoneAppChoices(phoneApps.apps) : desktopAppChoices(desktopApps.apps),
  );
  const rows = $derived(distractionsAppPickerRows(
    choices,
    initiallyChosen.filter((app) => app.platform === activePlatform),
    query,
  ));
  const chosenKeys = $derived(new Set(chosen.map(distractionsListedAppKey)));

  onMount(() => {
    const stopFollowing = phoneApps.follow();
    if (!desktopApps.supported) void phoneApps.load();
    else if (platform !== "mobile") void desktopApps.load();
    return stopFollowing;
  });
</script>

{#snippet content()}
  <div class={cn("flex shrink-0 flex-col gap-3", TOUCH_PICKERS ? "px-5 pt-1 pb-3" : "px-4 pt-4 pb-3")}>
    <h2 class="text-[1rem] font-semibold text-foreground">{title}</h2>
    {#if platforms.length > 1}
      <div class="flex gap-2" role="group" aria-label={title}>
        {#each platforms as choice (choice)}
          <button
            type="button"
            aria-pressed={choice === activePlatform}
            onclick={() => { pickedPlatform = choice; }}
            class={cn(
              "min-h-8 rounded-full border px-3 text-[0.8rem] font-medium",
              choice === activePlatform
                ? "border-foreground/25 bg-foreground/5 text-foreground"
                : "border-border text-muted-foreground hover:text-foreground",
            )}
          >
            {t(PLATFORM_LABEL_KEYS[choice])}
          </button>
        {/each}
      </div>
    {/if}
    <SearchField
      bind:value={query}
      inline
      focusOnMount={OPENING_MAY_FOCUS_TEXT}
      label={t("settings.distractions.appSelector.search")}
      clearLabel={t("settings.distractions.apps.clearSearch")}
    />
  </div>

  <div
    class={cn("min-h-0 flex-1 overflow-y-auto overscroll-contain", TOUCH_PICKERS ? "px-3" : "px-2")}
    data-sheet-scroll
  >
    {#if source.pending}
      <Loading layout="rows" rows={6} label={t("settings.distractions.appSelector.loading")} />
    {:else if source.failed && choices.length === 0}
      <Notice layout="fill" message={t("settings.distractions.appSelector.loadError")} onRetry={() => source.retry()} />
    {:else}
      <ul class="flex flex-col">
        {#each rows as row (distractionsListedAppKey(row))}
          <li>
            <label
              class={cn(
                "flex min-w-0 cursor-pointer items-center gap-3 rounded-md px-2 hover:bg-accent has-focus-visible:bg-accent",
                TOUCH_PICKERS ? "min-h-12 text-[0.933333rem]" : "min-h-9 text-[0.866667rem]",
              )}
            >
              <Checkbox
                checked={chosenKeys.has(distractionsListedAppKey(row))}
                onChange={(checked) => onChange(distractionsListedAppFrom(row), checked)}
              />
              <span class="min-w-0 flex-1 truncate text-foreground">{row.name}</span>
              {#if row.category}
                <span class="shrink-0 text-[0.8rem] text-muted-foreground">{t(distractionsCategoryLabelKey(row.category))}</span>
              {/if}
            </label>
          </li>
        {:else}
          <li class="px-2 py-6 text-center text-[0.866667rem] text-muted-foreground">{t("settings.distractions.appSelector.empty")}</li>
        {/each}
      </ul>
    {/if}
  </div>

  <footer class={cn("flex shrink-0 justify-end", TOUCH_PICKERS ? "px-5 pt-3 pb-5" : "px-4 pt-3 pb-4")}>
    <button
      type="button"
      class={cn(SETTINGS_PRIMARY_BUTTON_CLASS, TOUCH_PICKERS && "h-11 w-full")}
      onclick={onClose}
    >
      {t("settings.distractions.apps.done")}
    </button>
  </footer>
{/snippet}

{#if TOUCH_PICKERS}
  <BottomSheet label={title} {root} {onClose}>
    <div class="flex h-[80dvh] max-h-full min-h-0 flex-col">
      {@render content()}
    </div>
  </BottomSheet>
{:else}
  <PickerDialog label={title} class="flex h-[min(36rem,100%)] max-w-md flex-col overflow-hidden p-0" {onClose}>
    {@render content()}
  </PickerDialog>
{/if}
