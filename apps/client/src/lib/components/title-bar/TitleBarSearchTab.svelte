<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FileText from "@lucide/svelte/icons/file-text";
  import Folder from "@lucide/svelte/icons/folder";
  import Hash from "@lucide/svelte/icons/hash";
  import Search from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";
  import NotesPageIcon from "$lib/components/notes/pages/NotesPageIcon.svelte";
  import ProjectIcon from "$lib/components/projects/ProjectIcon.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import {
    searchPlaceKey,
    type SearchClientPlace,
    type SearchResult,
  } from "$lib/api/navigation-search";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { LocalizedError, technicalErrorDetail, userErrorMessage } from "$lib/i18n/user-errors";
  import { availableAppViews, isView, type View } from "$lib/navigation";
  import { NOTES_PAGE_CHROME_EMOJI_SCALE } from "$lib/notes/pages/icon";
  import { projectEditAccess } from "$lib/projects/edit-access";
  import { DEFAULT_PROJECT_GROUP_ICON, DEFAULT_PROJECT_ICON, type ProjectHostedViewType } from "$lib/projects/types";
  import { canAddProjectViewType } from "$lib/projects/views";
  import { SearchDraftController } from "$lib/search-tab/draft.svelte";
  import { highlightSegments, type SearchTabRow } from "$lib/search-tab/draft";
  import { emptyFrecency, inputBoosts, placeWeights } from "$lib/search-tab/frecency";
  import { readFrecency, recordPlaceUse } from "$lib/search-tab/frecency-storage";
  import { SEARCH_TAB_DIGIT_PICKS } from "$lib/search-tab/keys";
  import { hostedPlaceLocation, resolveSearchPick, type SearchPickContext } from "$lib/search-tab/pick";
  import { sameSearchClientPlaces, searchClientPlaces, type SearchChannelSource } from "$lib/search-tab/places";
  import { SearchSession } from "$lib/search-tab/session";
  import { getChat } from "$lib/stores/chat.svelte";
  import { getNotes } from "$lib/stores/notes.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { getProjects } from "$lib/stores/projects.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { cn } from "$lib/utils";
  import { activeVaultIdentity } from "$lib/vault/active-vault";
  import {
    workspaceTabFullLabel,
    workspaceTabIcon,
    workspaceTabKindIcon,
    workspaceTabKindLabel,
  } from "$lib/workspace-tabs/presentation";

  let {
    focusRequest,
    listOpenTabs,
  }: {
    /** Grows each time the person asks for a new tab, so the field takes focus again. */
    focusRequest: number;
    /** List the open tabs below the places, for when the strip cannot show them all. */
    listOpenTabs: boolean;
  } = $props();

  const ICON_SIZE = 13;
  const ICON_STROKE_WIDTH = 1.6;
  const EMOJI_SCALE = 0.94;

  const tabs = getWorkspaceTabs();
  const projects = getProjects();
  const chat = getChat();
  const notes = getNotes();
  const projectPeople = getProjectPeople();
  const { t } = getLocalization();

  const kinds = availableAppViews();
  const chatAvailable = kinds.includes("chat");
  const vaultId = activeVaultIdentity();
  const frecency = vaultId === null ? emptyFrecency() : readFrecency(vaultId, Date.now());
  const sessionId = crypto.randomUUID();
  const listId = `search-tab-${sessionId}`;

  let draftElement: HTMLDivElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();

  const channels = $derived<SearchChannelSource[]>(
    chatAvailable && chat.loaded
      ? projects.projects.flatMap((project) =>
        chat.listedChannelsForProject(project.id).map((channel) => ({
          id: channel.id,
          projectId: project.id,
          name: channel.name,
        })),
      )
      : [],
  );
  const places = $derived(searchClientPlaces({
    kinds,
    kindTitle: (kind) => workspaceTabKindLabel(kind, t),
    groups: projects.groups,
    projects: projects.projects,
    channels,
  }));
  const groupIcons = $derived(new Map(projects.groups.map((group) => [group.id, group.icon])));
  const projectIcons = $derived(new Map(projects.projects.map((project) => [project.id, project.icon])));
  const pageIcons = $derived(new Map(notes.pages.map((page) => [page.id, page.icon])));

  const session = new SearchSession(sessionId, {
    places: () => places,
    weights: () => placeWeights(frecency, Date.now()),
  });

  const controller = new SearchDraftController({
    search: (request) => session.search(request),
    boosts: (query) => inputBoosts(frecency, query, Date.now()),
    kindResults: () => kinds.map(kindResult),
    listedTabIds: () => (listOpenTabs ? tabs.tabs.map((tab) => tab.id) : []),
    open: openResult,
    activateTab: (tabId) => tabs.activate(tabId),
    close: () => tabs.closeSearchDraft(),
  });

  const draft = $derived(controller.state);
  const opening = $derived(controller.opening);
  const browsing = $derived(draft.query === "" && draft.scopes.length === 0);
  const numbered = $derived(draft.query === "");
  const firstTabRow = $derived(draft.rows.findIndex((row) => row.type === "tab"));
  const openFailedLabel = $derived.by(() => {
    if (opening.type !== "failed") return null;
    const row = draft.rows.find((candidate) => candidate.key === opening.key);
    return row ? rowLabel(row) : null;
  });


  function kindResult(kind: View): SearchResult {
    return {
      key: searchPlaceKey("kind", kind),
      kind: "kind",
      id: kind,
      title: workspaceTabKindLabel(kind, t),
      path: [],
      projectId: null,
      highlights: [],
      dimmed: false,
      hasChildren: false,
    };
  }

  function pickContext(): SearchPickContext {
    return {
      hostedViewId: (projectId, viewType) =>
        projects.viewsForProject(projectId).find((view) => view.viewType === viewType)?.id ?? null,
      canAddHostedView: (projectId, viewType) => canAddHostedView(projectId, viewType),
      kinds,
    };
  }

  function canAddHostedView(projectId: string, viewType: ProjectHostedViewType): boolean {
    if (!projects.hostableViewTypes.includes(viewType)) return false;
    const views = projects.views.filter((view) => view.projectId === projectId);
    return canAddProjectViewType(views, viewType) && projectEditAccess(projectPeople.read(projectId)).structure;
  }

  /** Open a picked place: a kind, a project, or a page or channel inside its project's view, adding that view first. */
  async function openResult(result: SearchResult, typed: string, isCurrent: () => boolean): Promise<void> {
    await projects.ensureLoaded();
    if (!isCurrent()) return;
    const pick = resolveSearchPick(result, pickContext());
    if (pick === null) throw new LocalizedError(t("titleBar.search.cannotOpen"));
    switch (pick.type) {
      case "kind":
        tabs.openKind(pick.kind);
        break;
      case "open":
        tabs.openLocation(pick.level, pick.location, { atEnd: true });
        break;
      case "add-view": {
        let viewId: string;
        try {
          viewId = await projects.addView(pick.projectId, pick.viewType);
        } catch (error) {
          if (!pick.fallback || !isCurrent()) throw error;
          console.warn("Failed to add a project view for the search tab; opening the place on its own:", error);
          tabs.openLocation("item", pick.fallback, { atEnd: true });
          break;
        }
        if (!isCurrent()) return;
        tabs.openLocation("item", hostedPlaceLocation(pick.projectId, viewId, pick.place), { atEnd: true });
        break;
      }
    }
    if (vaultId !== null) recordPlaceUse(vaultId, result.key, typed, Date.now());
  }

  function rowLabel(row: SearchTabRow): string {
    if (row.type === "place") return row.result.title;
    const tab = tabs.tabs.find((candidate) => candidate.id === row.tabId);
    return tab ? workspaceTabFullLabel(tab, t) : "";
  }

  function rowId(index: number): string {
    return `${listId}-row-${index}`;
  }

  function handleKeydown(event: KeyboardEvent): void {
    const field = event.currentTarget instanceof HTMLInputElement ? event.currentTarget : null;
    const start = field?.selectionStart ?? 0;
    const end = field?.selectionEnd ?? 0;
    const length = field?.value.length ?? 0;
    const used = controller.handleKey(event, {
      caretAtStart: start === 0 && end === 0,
      caretAtEnd: start === length && end === length,
    });
    if (used) {
      event.preventDefault();
      event.stopPropagation();
    }
  }

  async function focusField(): Promise<void> {
    await tick();
    input?.focus();
  }

  $effect(() => {
    void focusRequest;
    untrack(() => void focusField());
  });

  // Keep the highlighted row in view as the keys move it.
  $effect(() => {
    const index = draft.highlight;
    void draft.rows;
    untrack(() => {
      document.getElementById(rowId(index))?.scrollIntoView({ block: "nearest" });
    });
  });

  // Send changed places to the backend and search again, so a project renamed or a channel loaded shows at once.
  let sentPlaces: readonly SearchClientPlace[] | null = null;
  $effect(() => {
    const next = places;
    untrack(() => {
      if (sentPlaces === null || sameSearchClientPlaces(sentPlaces, next)) {
        sentPlaces = next;
        return;
      }
      sentPlaces = next;
      session.updatePlaces().then(
        () => controller.refresh(),
        (error: unknown) => console.warn("Failed to update the search tab places:", error),
      );
    });
  });

  onMount(() => {
    if (!projects.loaded) {
      projects.ensureLoaded().catch((error: unknown) => console.warn("Failed to load projects for the search tab:", error));
    }
    if (chatAvailable && !chat.loaded) {
      chat.ensureLoaded().catch((error: unknown) => console.warn("Failed to load channels for the search tab:", error));
    }
  });

  onDestroy(() => {
    controller.dispose();
    session.dispose();
  });
</script>

{#snippet rowIcon(row: SearchTabRow)}
  {#if row.type === "tab"}
    {@const tab = tabs.tabs.find((candidate) => candidate.id === row.tabId)}
    {#if tab}
      {@const Icon = workspaceTabIcon(tab)}
      <Icon size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
    {/if}
  {:else if row.result.kind === "kind" && isView(row.result.id)}
    {@const Icon = workspaceTabKindIcon(row.result.id)}
    <Icon size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
  {:else if row.result.kind === "group"}
    <ProjectIcon name={groupIcons.get(row.result.id) ?? DEFAULT_PROJECT_GROUP_ICON} size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} emojiScale={EMOJI_SCALE} class="shrink-0" />
  {:else if row.result.kind === "project"}
    <ProjectIcon name={projectIcons.get(row.result.id) ?? DEFAULT_PROJECT_ICON} size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} emojiScale={EMOJI_SCALE} class="shrink-0" />
  {:else if row.result.kind === "channel"}
    <Hash size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
  {:else if row.result.kind === "folder"}
    <Folder size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
  {:else}
    {@const icon = pageIcons.get(row.result.id)}
    {#if icon}
      <NotesPageIcon {icon} size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} emojiScale={NOTES_PAGE_CHROME_EMOJI_SCALE} class="shrink-0" />
    {:else}
      <FileText size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
    {/if}
  {/if}
{/snippet}

<div
  bind:this={draftElement}
  class="titlebar-tab titlebar-search-tab relative z-1 flex items-center gap-1.5 rounded-md bg-card pl-2.5 pr-1 text-sm font-medium text-foreground shadow-(--tab-active-shadow) dark:text-white"
  data-active=""
  role="presentation"
  onwheel={(event) => event.stopPropagation()}
>
  <Search size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0 opacity-60" aria-hidden="true" />
  <input
    bind:this={input}
    type="text"
    value={draft.query}
    oninput={(event) => controller.setQuery(event.currentTarget.value)}
    onkeydown={handleKeydown}
    placeholder={t("titleBar.search.placeholder")}
    role="combobox"
    aria-label={t("titleBar.search.label")}
    aria-expanded="true"
    aria-controls={listId}
    aria-autocomplete="list"
    aria-activedescendant={draft.rows.length > 0 ? rowId(draft.highlight) : undefined}
    autocomplete="off"
    spellcheck="false"
    class="field-bare min-w-0 flex-1 text-sm"
  />
  <button
    type="button"
    tabindex="-1"
    class="flex size-4.5 shrink-0 items-center justify-center rounded-sm opacity-70 hover:bg-sidebar-accent hover:opacity-100"
    aria-label={t("titleBar.tab.closeTab")}
    title={t("titleBar.tab.closeTab")}
    onmousedown={(event) => event.preventDefault()}
    onclick={() => tabs.closeSearchDraft()}
  >
    <X size={12} strokeWidth={1.75} />
  </button>
</div>

<div
  use:portal
  use:anchoredPopover={{ anchor: draftElement, inside: [draftElement], onOutside: () => tabs.closeSearchDraft(), horizontalAlign: "start" }}
  class="surface-floating fixed z-90 flex w-[min(36rem,100vw_-_1rem)] flex-col overflow-hidden"
  data-app-floating-surface
>
  {#if draft.scopes.length > 0}
    <nav class="flex min-w-0 shrink-0 items-center gap-1 truncate px-3 pt-2 text-panel-detail text-muted-foreground" aria-label={t("titleBar.search.scopePath")}>
      <button
        type="button"
        tabindex="-1"
        class="shrink-0 hover:text-popover-foreground"
        onmousedown={(event) => event.preventDefault()}
        onclick={() => controller.scopeTo(0)}
      >{t("titleBar.search.allPlaces")}</button>
      {#each draft.scopes as scope, depth (scope.key)}
        <span aria-hidden="true">/</span>
        {#if depth === draft.scopes.length - 1}
          <span class="truncate font-medium text-popover-foreground" aria-current="location">{scope.title}</span>
        {:else}
          <button
            type="button"
            tabindex="-1"
            class="truncate hover:text-popover-foreground"
            onmousedown={(event) => event.preventDefault()}
            onclick={() => controller.scopeTo(depth + 1)}
          >{scope.title}</button>
        {/if}
      {/each}
    </nav>
  {/if}

  <div
    id={listId}
    class="surface-floating-body flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden"
    role="listbox"
    aria-label={t("titleBar.search.results")}
    use:scrollEdgeFadeAction
  >
    {#if opening.type === "failed"}
      <Notice
        class="px-3 py-2"
        message={userErrorMessage(opening.error, t("titleBar.search.openFailed", openFailedLabel ?? ""))}
        copy={technicalErrorDetail(opening.error) ?? undefined}
        onRetry={openFailedLabel === null ? undefined : () => controller.retryOpen()}
        onDismiss={() => controller.dismissOpenFailure()}
      />
    {/if}
    {#if draft.failure}
      <Notice
        class="px-3 py-2"
        message={t("titleBar.search.searchFailed")}
        copy={technicalErrorDetail(draft.failure.error) ?? undefined}
        onRetry={() => controller.retry()}
      />
    {:else if !draft.answered}
      <Loading layout="rows" rows={3} label={t("common.loading")} />
    {:else if draft.rows.length === 0}
      <p class="px-2 py-1.5 text-panel-detail text-muted-foreground">{t("titleBar.search.noResults")}</p>
    {/if}
    {#if draft.answered && !draft.failure}
      {#each draft.rows as row, index (row.key)}
        {#if browsing && index === firstTabRow}
          {#if index > 0}<div role="separator" class="menu-separator"></div>{/if}
          <p class="menu-label">{t("titleBar.tab.openTabs")}</p>
        {/if}
        {@const label = rowLabel(row)}
        {@const digit = numbered && index < SEARCH_TAB_DIGIT_PICKS ? String(index + 1) : null}
        {@const place = row.type === "place" ? row.result : null}
        <!-- The field owns the keys and points at the highlighted option, as a combobox does. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          id={rowId(index)}
          role="option"
          aria-selected={index === draft.highlight}
          aria-keyshortcuts={digit ?? undefined}
          tabindex="-1"
          class={cn("menu-item", place?.dimmed && "opacity-60")}
          data-highlighted={index === draft.highlight || undefined}
          onpointermove={() => controller.highlight(index)}
          onmousedown={(event) => event.preventDefault()}
          onclick={() => controller.pick(index)}
        >
          {@render rowIcon(row)}
          <span class="min-w-0 flex-1 truncate">
            {#if place}
              {#each highlightSegments(place.title, place.highlights) as segment, part (part)}
                {#if segment.match}<span class="font-semibold text-popover-foreground">{segment.text}</span>{:else}{segment.text}{/if}
              {/each}
              {#if place.path.length > 0}
                <span class="ml-1.5 text-panel-detail text-muted-foreground">{place.path.join(" / ")}</span>
              {/if}
            {:else}
              {label}
            {/if}
          </span>
          {#if opening.type === "opening" && opening.key === row.key}
            <Loading layout="inline" label={t("common.loading")} />
          {/if}
          {#if digit !== null}
            <span class="shrink-0 text-panel-detail text-muted-foreground tabular-nums">{t("common.pressKey", digit)}</span>
          {/if}
          {#if row.type === "tab" && row.tabId === tabs.activeTabId}
            <Check class="size-3.5 shrink-0" aria-hidden="true" />
          {/if}
          {#if place?.hasChildren}
            <button
              type="button"
              tabindex="-1"
              class="flex size-4 shrink-0 items-center justify-center rounded-sm text-popover-foreground/60 hover:text-popover-foreground"
              aria-label={t("titleBar.search.showInside", label)}
              title={t("titleBar.search.showInside", label)}
              onmousedown={(event) => event.preventDefault()}
              onclick={(event) => {
                event.stopPropagation();
                controller.scopeIn(index);
              }}
            >
              <ChevronRight size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
            </button>
          {/if}
        </div>
      {/each}
    {/if}
  </div>
</div>

<style>
  /* Wide enough to type in even when the tabs around it shrink or show only their icons. */
  .titlebar-search-tab {
    flex: 0 1 auto;
    width: 12.5rem;
    min-width: 7.5rem;
    height: 28px;
  }
</style>
