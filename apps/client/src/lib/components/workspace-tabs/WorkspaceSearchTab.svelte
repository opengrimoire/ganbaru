<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Database from "@lucide/svelte/icons/database";
  import FileText from "@lucide/svelte/icons/file-text";
  import Hash from "@lucide/svelte/icons/hash";
  import Search from "@lucide/svelte/icons/search";
  import NotesPageIcon from "$lib/components/notes/pages/NotesPageIcon.svelte";
  import {
    PROJECT_VIEW_TYPE_ICONS,
    projectViewLabel,
  } from "$lib/components/projects/sidebar/project-view-presentation";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import type { SearchClientPlace, SearchResult, SearchRouteSegment } from "$lib/api/navigation-search";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { LocalizedError, technicalErrorDetail, userErrorMessage } from "$lib/i18n/user-errors";
  import { availableAppViews, isView } from "$lib/navigation";
  import { NOTES_PAGE_CHROME_EMOJI_SCALE } from "$lib/notes/pages/icon";
  import type { ProjectViewType } from "$lib/projects/types";
  import { SearchDraftController } from "$lib/search-tab/draft.svelte";
  import { highlightSegments, type SearchTabRow } from "$lib/search-tab/draft";
  import { emptyFrecency, inputBoosts, placeWeights } from "$lib/search-tab/frecency";
  import { readFrecency, recordPlaceUse } from "$lib/search-tab/frecency-storage";
  import { resolveSearchPick } from "$lib/search-tab/pick";
  import {
    sameSearchClientPlaces,
    searchClientPlaces,
    type SearchAppSource,
    type SearchChannelSource,
    type SearchViewSource,
  } from "$lib/search-tab/places";
  import { SearchSession } from "$lib/search-tab/session";
  import { getChat } from "$lib/stores/chat.svelte";
  import { getNotes } from "$lib/stores/notes.svelte";
  import { placeOpenContext, runPlaceOpen } from "$lib/stores/place-opener";
  import { getProjects } from "$lib/stores/projects.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { cn } from "$lib/utils";
  import { activeVaultIdentity } from "$lib/vault/active-vault";
  import { workspaceTabFullLabel, workspaceTabKindIcon, workspaceTabKindLabel } from "$lib/workspace-tabs/presentation";
  import WorkspaceTabIcon from "$lib/components/workspace-tabs/WorkspaceTabIcon.svelte";

  let {
    focusRequest,
    listOpenTabs,
    phone = false,
  }: {
    /** Grows each time the person asks for the address field, so it takes the keyboard again. */
    focusRequest: number;
    /** List the open tabs below the places, for when the strip cannot show them all. */
    listOpenTabs: boolean;
    /** Draw the field at the phone top bar scale, with body size text and a larger icon. */
    phone?: boolean;
  } = $props();

  const ICON_SIZE = 13;
  const ICON_STROKE_WIDTH = 1.6;
  /** The field draws its icon and text where the tab draws its own, so opening it changes only their color. */
  const FIELD_ICON_SIZE = 14;
  const FIELD_ICON_STROKE_WIDTH = 1.5;
  /** Phone field icon, sized to sit beside body size text. */
  const PHONE_FIELD_ICON_SIZE = 18;
  /** A wait for results shorter than this shows no list at all, as other loaders wait before showing. */
  const SEARCH_WAIT_REVEAL_MS = 300;

  const tabs = getWorkspaceTabs();
  const projects = getProjects();
  const chat = getChat();
  const notes = getNotes();
  const { t } = getLocalization();

  const chatAvailable = availableAppViews().includes("chat");
  const vaultId = activeVaultIdentity();
  const frecency = vaultId === null ? emptyFrecency() : readFrecency(vaultId, Date.now());
  const sessionId = crypto.randomUUID();
  const listId = `search-tab-${sessionId}`;

  let draftElement: HTMLDivElement | undefined = $state();
  let listElement: HTMLDivElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();
  /** The results show only while the field has the keyboard, as a browser's address bar does. */
  let focused = $state(false);
  /** An input method is composing text, so the inline completion stays hidden until it commits. */
  let composing = $state(false);
  /** The field scrolled its text sideways, so the completion after it would not line up. */
  let overflowing = $state(false);
  /** Where the keyboard was before the field took it, given back when the field closes without going anywhere. */
  const returnFocus = document.activeElement instanceof HTMLElement && document.activeElement !== document.body
    ? document.activeElement
    : null;
  let navigated = false;

  const views = $derived<SearchViewSource[]>(
    projects.projects.flatMap((project) =>
      projects.viewsForProject(project.id)
        .filter((view) => (view.viewType !== "notes" && view.viewType !== "chat")
          || projects.contentViewTypes.includes(view.viewType))
        .map((view) => ({
          id: view.id,
          projectId: project.id,
          viewType: view.viewType,
          title: projectViewLabel(t, view),
        })),
    ),
  );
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
  $effect(() => {
    if (!chatAvailable || !chat.loaded) return;
    const projectIds = projects.projects.map((project) => project.id);
    untrack(() => void chat.ensureProjectChannels(projectIds));
  });
  /** Calendar is a place wherever tabs can show it; the Projects area is one only while there is no project to land in instead. */
  const apps = $derived<SearchAppSource[]>(
    tabs.kinds
      .filter((view) => view === "calendar" || (view === "projects" && projects.projects.length === 0))
      .map((view) => ({ id: view, title: workspaceTabKindLabel(view, t) })),
  );
  const places = $derived(
    searchClientPlaces({ apps, groups: projects.groups, projects: projects.projects, views, channels }),
  );
  const viewTypes = $derived(new Map<string, ProjectViewType>(views.map((view) => [view.id, view.viewType])));
  const pageIcons = $derived(new Map(notes.pages.map((page) => [page.id, page.icon])));

  const session = new SearchSession(sessionId, {
    places: () => places,
    weights: () => placeWeights(frecency, Date.now()),
  });

  const controller = new SearchDraftController({
    search: (request) => session.search(request),
    boosts: (query) => inputBoosts(frecency, query, Date.now()),
    listedTabIds: () => (listOpenTabs ? tabs.tabs.map((tab) => tab.id) : []),
    open: openResult,
    activateTab: (tabId) => {
      navigated = true;
      tabs.activate(tabId);
    },
    close: dismiss,
  });

  const draft = $derived(controller.state);
  const opening = $derived(controller.opening);
  const completion = $derived(composing || overflowing ? "" : controller.completion);
  const browsing = $derived(draft.query.trim() === "");
  /** Nothing to list before typing, unless the strip hides tabs, so no empty list hangs under the field. */
  const emptyList = $derived(
    browsing && draft.answered && !draft.failure && draft.rows.length === 0 && opening.type === "idle",
  );
  /** A load of the places that failed, so the list stops waiting for it and answers from what it has. */
  let projectsLoadFailed = $state(false);
  let chatLoadFailed = $state(false);
  const placesSettled = $derived(
    (projects.loaded || projectsLoadFailed) && (!chatAvailable || chat.loaded || chatLoadFailed),
  );
  /**
   * Typed text with no rows to show yet, because its search or the places it searches are still coming, so the list
   * waits instead of saying nothing matches just before the results land.
   */
  const waiting = $derived(
    !browsing && !draft.failure && draft.rows.length === 0 && (!draft.answered || draft.pending !== null || !placesSettled),
  );
  /** Whether a wait lasted long enough to show the list with its loader; a short one shows nothing. */
  let waitShown = $state(false);
  const firstTabRow = $derived(draft.rows.findIndex((row) => row.type === "tab"));
  const failedRow = $derived(
    opening.type === "failed" ? (draft.rows.find((candidate) => candidate.key === opening.key) ?? null) : null,
  );

  /** Open a picked place inside its project, adding the project's Notes or Chat view first when it lacks one. */
  async function openResult(result: SearchResult, typed: string, isCurrent: () => boolean): Promise<void> {
    await projects.ensureLoaded();
    if (!isCurrent()) return;
    const pick = resolveSearchPick(result, placeOpenContext());
    if (pick === null) throw new LocalizedError(t("titleBar.search.cannotOpen"));
    if (!(await runPlaceOpen(pick, tabs.navigate, isCurrent))) return;
    if (vaultId !== null) recordPlaceUse(vaultId, result.key, typed, Date.now());
    navigated = true;
  }

  function rowLabel(row: SearchTabRow): string {
    if (row.type === "place") return row.result.title;
    const tab = tabs.tabs.find((candidate) => candidate.id === row.tabId);
    return tab ? workspaceTabFullLabel(tab, t) : "";
  }

  /** The route read aloud and shown on hover, outermost first. */
  function routeLabel(route: readonly SearchRouteSegment[]): string {
    return route.map((segment) => segment.title).join(" / ");
  }

  function rowId(index: number): string {
    return `${listId}-row-${index}`;
  }

  function measureOverflow(): void {
    overflowing = input !== undefined && input.scrollWidth > input.clientWidth;
  }

  function handleKeydown(event: KeyboardEvent): void {
    const field = event.currentTarget instanceof HTMLInputElement ? event.currentTarget : null;
    const length = field?.value.length ?? 0;
    const used = controller.handleKey(event, {
      caretAtEnd: field?.selectionStart === length && field.selectionEnd === length,
    });
    if (used) {
      event.preventDefault();
      event.stopPropagation();
    }
  }

  /**
   * Leave the field without going anywhere: a tab that shows a place puts its label back, and a new tab keeps its
   * field but lets go of the keyboard.
   */
  function dismiss(): void {
    tabs.closeAddress();
    input?.blur();
  }

  function handleFocusOut(event: FocusEvent): void {
    const next = event.relatedTarget;
    if (next instanceof Node && (draftElement?.contains(next) || listElement?.contains(next))) return;
    focused = false;
    // A phone keyboard's Go key can drop the keyboard while the picked place opens; the open closes the field itself.
    if (controller.opening.type === "opening") return;
    tabs.closeAddress();
  }

  /** The keyboard's Go key, or Enter where no keydown reported it, picks the highlighted row as Enter does. */
  function handleSubmit(event: SubmitEvent): void {
    event.preventDefault();
    controller.pick(null);
  }

  function restoreFocus(): void {
    if (navigated || !returnFocus?.isConnected) return;
    const focused = document.activeElement;
    if (focused !== null && focused !== document.body && focused !== input) return;
    returnFocus.focus({ preventScroll: true });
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

  // Check after each change of text whether the field still shows all of it, so the completion lines up.
  $effect(() => {
    void draft.query;
    untrack(() => void tick().then(measureOverflow));
  });

  // A place that failed to open after the keyboard dropped takes the field back, so its notice and retry show.
  $effect(() => {
    if (opening.type === "failed" && !untrack(() => focused)) untrack(() => input?.focus());
  });

  $effect(() => {
    if (!waiting) {
      waitShown = false;
      return;
    }
    const timer = setTimeout(() => { waitShown = true; }, SEARCH_WAIT_REVEAL_MS);
    return () => clearTimeout(timer);
  });

  // Send changed places to the backend and search again, so a project renamed or a channel loaded shows at once. The
  // search starts before the list renders and waits for the update, so the list never shows the answer from before.
  let sentPlaces: readonly SearchClientPlace[] | null = null;
  $effect.pre(() => {
    const next = places;
    untrack(() => {
      if (sentPlaces === null || sameSearchClientPlaces(sentPlaces, next)) {
        sentPlaces = next;
        return;
      }
      sentPlaces = next;
      session.updatePlaces().catch((error: unknown) => console.warn("Failed to update the search tab places:", error));
      controller.refresh();
    });
  });

  onMount(() => {
    if (!projects.loaded) {
      projects.ensureLoaded().catch((error: unknown) => {
        console.warn("Failed to load projects for the search tab:", error);
        projectsLoadFailed = true;
      });
    }
    if (chatAvailable && !chat.loaded) {
      chat.ensureLoaded().catch((error: unknown) => {
        console.warn("Failed to load channels for the search tab:", error);
        chatLoadFailed = true;
      });
    }
  });

  onDestroy(() => {
    restoreFocus();
    controller.dispose();
    session.dispose();
  });
</script>

{#snippet rowIcon(row: SearchTabRow)}
  {#if row.type === "tab"}
    {@const tab = tabs.tabs.find((candidate) => candidate.id === row.tabId)}
    {#if tab}
      <WorkspaceTabIcon {tab} size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
    {/if}
  {:else if row.result.kind === "app"}
    {@const Icon = isView(row.result.id) ? workspaceTabKindIcon(row.result.id) : FileText}
    <Icon size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
  {:else if row.result.kind === "view"}
    {@const viewType = viewTypes.get(row.result.id)}
    {@const Icon = viewType ? PROJECT_VIEW_TYPE_ICONS[viewType] : FileText}
    <Icon size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
  {:else if row.result.kind === "channel"}
    <Hash size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
  {:else if row.result.kind === "database"}
    <Database size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
  {:else}
    {@const icon = pageIcons.get(row.result.id)}
    {#if icon}
      <NotesPageIcon {icon} size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} emojiScale={NOTES_PAGE_CHROME_EMOJI_SCALE} class="shrink-0" />
    {:else}
      <FileText size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
    {/if}
  {/if}
{/snippet}

{#snippet highlighted(text: string, ranges: readonly (readonly [number, number])[], matchClass: string)}
  {#each highlightSegments(text, ranges) as segment, part (part)}
    {#if segment.match}<span class={matchClass}>{segment.text}</span>{:else}{segment.text}{/if}
  {/each}
{/snippet}

<div
  bind:this={draftElement}
  class={cn("flex h-full min-w-0 flex-1 items-center pr-1", phone ? "gap-2 pl-3.5" : "gap-1.5 pl-3")}
  role="presentation"
  onwheel={(event) => event.stopPropagation()}
  onfocusin={() => (focused = true)}
  onfocusout={handleFocusOut}
  onmousedown={(event) => { if (event.button === 2) dismiss(); }}
>
  <Search size={phone ? PHONE_FIELD_ICON_SIZE : FIELD_ICON_SIZE} strokeWidth={FIELD_ICON_STROKE_WIDTH} class="shrink-0 opacity-60" aria-hidden="true" />
  <form class="relative flex min-w-0 flex-1 items-center" onsubmit={handleSubmit}>
    <input
      bind:this={input}
      type="text"
      value={draft.query}
      oninput={(event) => controller.setQuery(event.currentTarget.value)}
      onkeydown={handleKeydown}
      oncompositionstart={() => (composing = true)}
      oncompositionend={() => (composing = false)}
      placeholder={t("titleBar.search.placeholder")}
      role="combobox"
      aria-label={t("titleBar.search.label")}
      aria-expanded={focused}
      aria-controls={listId}
      aria-autocomplete="both"
      aria-activedescendant={draft.highlight >= 0 && draft.highlight < draft.rows.length ? rowId(draft.highlight) : undefined}
      autocomplete="off"
      spellcheck="false"
      enterkeyhint="go"
      class={cn("field-bare min-w-0 flex-1 font-medium", !phone && "text-sm")}
    />
    {#if focused && completion}
      <!-- The typed text, kept invisible, pushes the completion to where the caret ends. -->
      <div class={cn("pointer-events-none absolute inset-0 flex items-center overflow-hidden whitespace-pre font-medium", !phone && "text-sm")} aria-hidden="true">
        <span class="invisible">{draft.query}</span><span class="text-muted-foreground">{completion}</span>
      </div>
    {/if}
  </form>
</div>

{#if focused && !emptyList && (!waiting || waitShown)}
<!-- Wider than the shared floating widths, so a deep place shows its title and route on one line. -->
<div
  bind:this={listElement}
  use:portal
  use:anchoredPopover={{ anchor: draftElement, inside: [draftElement], onOutside: dismiss, horizontalAlign: "start" }}
  class="surface-floating fixed z-90 flex w-[min(36rem,100vw_-_1rem)] flex-col overflow-hidden"
  data-app-floating-surface
>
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
        message={userErrorMessage(opening.error, t("titleBar.search.openFailed", failedRow ? rowLabel(failedRow) : ""))}
        copy={technicalErrorDetail(opening.error) ?? undefined}
        onRetry={failedRow === null ? undefined : () => controller.retryOpen()}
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
    {:else if waiting}
      <!-- The list itself waited before showing, so the loader shows at once. -->
      <Loading layout="rows" rows={3} delay={0} label={t("common.loading")} />
    {:else if !draft.answered}
      <Loading layout="rows" rows={3} label={t("common.loading")} />
    {:else if draft.rows.length === 0 && !browsing}
      <p class="px-2 py-1.5 text-panel-detail text-muted-foreground">{t("titleBar.search.noResults")}</p>
    {/if}
    {#if draft.answered && !draft.failure}
      {#each draft.rows as row, index (row.key)}
        {#if browsing && index === firstTabRow}
          {#if index > 0}<div role="separator" class="menu-separator"></div>{/if}
          <p class="menu-label">{t("titleBar.tab.openTabs")}</p>
        {/if}
        {@const place = row.type === "place" ? row.result : null}
        <!-- The field owns the keys and points at the highlighted option, as a combobox does. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          id={rowId(index)}
          role="option"
          aria-selected={index === draft.highlight}
          tabindex="-1"
          class={cn("menu-item", place?.dimmed && "opacity-60")}
          data-highlighted={index === draft.highlight || undefined}
          onpointermove={() => controller.highlight(index)}
          onmousedown={(event) => event.preventDefault()}
          onclick={() => controller.pick(index)}
        >
          {@render rowIcon(row)}
          {#if place}
            <span class="max-w-3/5 shrink-0 truncate">
              {@render highlighted(place.title, place.highlights, "font-semibold text-popover-foreground")}
            </span>
            {#if place.route.length > 0}
              <span
                class="min-w-0 flex-1 truncate"
                title={routeLabel(place.route)}
              >
                <span class="rounded-sm bg-primary/10 px-1.5 py-px text-panel-detail text-primary">
                  {#each place.route as segment, depth (segment.key)}
                    {#if depth > 0}<span class="opacity-60"> / </span>{/if}
                    {@render highlighted(segment.title, segment.highlights, "font-semibold")}
                  {/each}
                </span>
              </span>
            {:else}
              <span class="flex-1"></span>
            {/if}
          {:else}
            <span class="min-w-0 flex-1 truncate">{rowLabel(row)}</span>
          {/if}
          {#if opening.type === "opening" && opening.key === row.key}
            <Loading layout="inline" label={t("common.loading")} />
          {/if}
          {#if row.type === "tab" && row.tabId === tabs.activeTabId}
            <Check class="size-3.5 shrink-0" aria-hidden="true" />
          {/if}
        </div>
      {/each}
    {/if}
  </div>
</div>
{/if}
