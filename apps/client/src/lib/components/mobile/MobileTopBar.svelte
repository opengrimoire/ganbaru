<script lang="ts" module>
  import type { Component } from "svelte";

  /** The address field, loaded once the database is ready because it reads the Projects, Notes, and Chat stores. */
  export type MobileSearchFieldComponent = Component<{ focusRequest: number; listOpenTabs: boolean; phone?: boolean }>;
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import Search from "@lucide/svelte/icons/search";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import type { MobileProjectPicture } from "$lib/mobile/project-pictures";
  import MobileTopBarLeading from "./MobileTopBarLeading.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { cn } from "$lib/utils";
  import { workspaceTabAddressLabel, workspaceTabHasContextSwitcher } from "$lib/workspace-tabs/presentation";

  /**
   * The Projects section's bar, shaped like a phone browser's: the open view's context switcher, the active tab's
   * address, which turns into the search field when tapped, and the tab count that opens the tab switcher.
   */
  let {
    project,
    SearchFieldSurface,
    searchFieldFailure,
    onRetrySearchField,
    onSearchShown,
    onOpenTabs,
  }: {
    /** The project the active tab is inside, or null when it is inside none or it is not known yet. */
    project: MobileProjectPicture | null;
    /** The address field, or null until it loads. */
    SearchFieldSurface: MobileSearchFieldComponent | null;
    /** Why the address field could not load, or null. */
    searchFieldFailure: string | null;
    onRetrySearchField: () => void;
    /** Told when the search field opens, whose results page covers the view, and when it leaves. */
    onSearchShown: (shown: boolean) => void;
    onOpenTabs: () => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const tabs = getWorkspaceTabs();
  const mobileBackStack = getMobileBackStack();

  /**
   * Whether the address shows the search field. It opens when the person taps the address or a new tab asks for it,
   * and not when a new tab is merely restored, so starting the app never raises the keyboard.
   */
  let editing = $state(false);
  let seenFocusRequest = untrack(() => tabs.address?.focusRequest ?? 0);
  const address = $derived(tabs.address);
  const activeTab = $derived(tabs.activeTab);
  const addressLabel = $derived(activeTab.location ? workspaceTabAddressLabel(activeTab, t) : t("titleBar.tab.newTab"));
  /** A new tab covers the last place, so the switcher of the view beneath it stays hidden. */
  const showsLeading = $derived(workspaceTabHasContextSwitcher(activeTab));
  const tabCount = $derived(tabs.tabs.length);

  $effect(() => {
    const current = address;
    if (current === null) {
      editing = false;
      return;
    }
    if (current.focusRequest === seenFocusRequest) return;
    seenFocusRequest = current.focusRequest;
    editing = true;
  });

  const searchShown = $derived(editing && SearchFieldSurface !== null && address !== null);

  $effect(() => {
    if (!searchShown) return;
    untrack(() => onSearchShown(true));
    return () => onSearchShown(false);
  });

  // System back leaves the field first, as it hides a phone browser's address editing.
  $effect(() => {
    if (!editing) return;
    return mobileBackStack.activate({ handle: stopEditing });
  });

  function stopEditing(): void {
    editing = false;
    tabs.closeAddress();
  }

  function editAddress(): void {
    tabs.editAddress();
    editing = true;
  }
</script>

<header
  class={cn(
    "mobile-top-bar relative flex h-(--mobile-topbar-h) shrink-0 items-center gap-0.5 pr-(--mobile-chrome-inset) text-foreground",
    showsLeading ? "pl-(--mobile-chrome-inset)" : "pl-2",
  )}
  style="background-color: var(--cal-bg);"
>
  {#if showsLeading}<MobileTopBarLeading tab={activeTab} {project} />{/if}
  <div class="flex h-10 min-w-0 flex-1 items-center rounded-full bg-accent/55" data-mobile-address>
    {#if editing && SearchFieldSurface && address}
      <SearchFieldSurface focusRequest={address.focusRequest} listOpenTabs={false} phone />
    {:else if editing && searchFieldFailure}
      <Notice class="min-w-0 flex-1 px-3 text-xs" message={searchFieldFailure} onRetry={onRetrySearchField} />
    {:else}
      <button
        type="button"
        class="flex h-full min-w-0 flex-1 items-center gap-2 rounded-full px-3.5 text-left font-medium"
        aria-label={t("titleBar.search.label")}
        onclick={editAddress}
      >
        {#if activeTab.location}
          <span class="min-w-0 truncate">{addressLabel}</span>
        {:else}
          <Search size={18} strokeWidth={1.5} class="shrink-0 opacity-60" aria-hidden="true" />
          <span class="min-w-0 truncate text-muted-foreground">{t("titleBar.search.placeholder")}</span>
        {/if}
      </button>
    {/if}
  </div>
  <button
    type="button"
    class="group flex h-12 w-(--mobile-chrome-column) shrink-0 items-center justify-center text-foreground"
    aria-label={t("titleBar.tab.showTabs", tabCount)}
    aria-haspopup="dialog"
    onclick={onOpenTabs}
    data-mobile-tabs-button
  >
    <span class="grid size-6 place-items-center rounded-[22%] border-[1.25px] border-current leading-none font-semibold tabular-nums transition-colors group-active:bg-accent/70 text-xs">
      {formatNumber(localization.locale, tabCount)}
    </span>
  </button>
</header>
