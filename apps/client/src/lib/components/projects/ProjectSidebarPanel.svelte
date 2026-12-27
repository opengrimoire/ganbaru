<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import Plus from "@lucide/svelte/icons/plus";
  import { isProjectNameTakenError } from "$lib/api/projects";
  import MobileSidebarPanel from "$lib/components/mobile/MobileSidebarPanel.svelte";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import ProjectLifecycleIcon from "$lib/components/projects/ProjectLifecycleIcon.svelte";
  import ProjectCreateForm from "$lib/components/projects/pickers/ProjectCreateForm.svelte";
  import SharedWithMeSection from "$lib/components/sharing/SharedWithMeSection.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import SidebarOrderMenu from "$lib/components/ui/SidebarOrderMenu.svelte";
  import StarredIconBadge from "$lib/components/ui/StarredIconBadge.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    buildProjectLists,
    filterProjectLists,
    projectListGroupId,
    projectListKey,
    UNGROUPED_PROJECT_LIST_KEY,
    type ProjectList,
    type ProjectListKey,
  } from "$lib/projects/lists";
  import { createDraftPictures } from "$lib/projects/draft-pictures.svelte";
  import { isProjectNameTaken, projectNameKey } from "$lib/projects/text";
  import type { Project } from "$lib/projects/types";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import { overflowTooltip } from "$lib/utils/overflow-tooltip";
  import { scrollOverflowAction } from "$lib/utils/scroll-overflow";
  import { createSidebarOrderDrag } from "$lib/utils/sidebar-order-drag.svelte";

  /**
   * The phone's project sidebar: every group with its projects, to pick the project the view shows. The top bar's
   * project button opens it in every view. Notes and Chat swipe open their own sidebar, so a swipe opens this one only
   * in the views without one.
   */
  let {
    open = $bindable(),
    swipeOpens = false,
    onProjectSelected = undefined,
  }: {
    open: boolean;
    /** Whether a swipe to the right on the view opens it too, which keeps its list ready so the first swipe is smooth. */
    swipeOpens?: boolean;
    /** Called once the view's project is the picked or created one. */
    onProjectSelected?: () => void;
  } = $props();

  /** The one name form that can be open: a new group, or a new project in one list. */
  type Draft =
    | { kind: "none" }
    | { kind: "group"; name: string; phase: "editing" | "saving" | "failed" }
    | {
      kind: "project";
      listKey: ProjectListKey;
      name: string;
      phase: "editing" | "saving" | "failed";
      /** Key of the last name the save refused as taken, which the loaded projects may not show. */
      refusedNameKey: string | null;
    };

  const ICON_STROKE_WIDTH = 1.5;
  const ACTION_ICON_SIZE = 18;

  const projects = useProjects();
  const preferences = getPreferences();
  const mobileBackStack = getMobileBackStack();
  const { t } = getLocalization();

  let query = $state("");
  let draft = $state<Draft>({ kind: "none" });
  /** The picture of the open name form. */
  const draftPictures = createDraftPictures<Exclude<Draft["kind"], "none">>(() => projects.automaticColor());
  /** The list outside every group has no stored group to keep this. */
  let ungroupedCollapsed = $state(false);

  const searchActive = $derived(query.trim().length > 0);
  const lists = $derived.by((): ProjectList<Project>[] => {
    const built = buildProjectLists(projects.visibleGroups(), projectsInGroup);
    if (searchActive) return filterProjectLists(built, query);
    // The list outside every group stays while empty, since its heading creates projects there.
    return built.some((list) => list.group === null)
      ? built
      : [...built, { key: UNGROUPED_PROJECT_LIST_KEY, group: null, projects: [] }];
  });

  const customOrder = $derived(preferences.projectsSidebarOrder === "custom" && !searchActive);
  const groupDrag = createSidebarOrderDrag({
    getIds: () => projects.visibleGroups().map((group) => group.id),
    enabled: () => customOrder,
    save: (orderedIds) => projects.reorderGroups(orderedIds),
    description: "project groups from the project sidebar",
  });
  const projectDrag = createSidebarOrderDrag({
    getIds: () => lists.flatMap((list) => list.projects.map((project) => project.id)),
    enabled: () => customOrder,
    isStarred: (projectId) => projects.isProjectStarred(projectId),
    kindOf: listKeyOfProject,
    save: async (orderedIds) => {
      const firstId = orderedIds[0];
      if (firstId) await projects.reorderProjectsInGroup(projectListGroupId(listKeyOfProject(firstId)), orderedIds);
    },
    description: "projects from the project sidebar",
  });
  $effect(() => groupDrag.reset);
  $effect(() => projectDrag.reset);

  $effect(() => {
    if (!open || draft.kind === "none") return;
    return mobileBackStack.activate({ handle: closeDraft });
  });

  function projectsInGroup(groupId: string | null): Project[] {
    return projects.showInactiveProjects
      ? projects.projectsForGroupIncludingInactive(groupId)
      : projects.projectsForGroup(groupId);
  }

  function listKeyOfProject(projectId: string): ProjectListKey {
    return projectListKey(projects.projectById(projectId)?.groupId ?? null);
  }

  function selectLabel(project: Project, list: ProjectList<Project>): string {
    return list.group
      ? t("projects.actions.selectProject", project.name, list.group.name)
      : t("projects.actions.selectUngroupedProject", project.name);
  }

  /** Whether a list hides its projects. A search shows every match, also in a collapsed group. */
  function isCollapsed(list: ProjectList<Project>): boolean {
    if (searchActive) return false;
    return list.group ? projects.groupById(list.group.id)?.collapsed ?? false : ungroupedCollapsed;
  }

  async function setCollapsed(list: ProjectList<Project>, collapsed: boolean): Promise<void> {
    if (!list.group) {
      ungroupedCollapsed = collapsed;
      return;
    }
    try {
      await projects.setGroupCollapsed(list.group.id, collapsed);
    } catch (error: unknown) {
      console.error("Failed to collapse or expand a group from the project sidebar", error);
    }
  }

  function openDraft(next: Draft): void {
    if (draft.kind !== "none") draftPictures.clear(draft.kind);
    draft = next;
  }

  function closeDraft(): void {
    openDraft({ kind: "none" });
  }

  function close(): void {
    open = false;
    query = "";
    closeDraft();
  }

  async function selectProject(projectId: string): Promise<void> {
    try {
      await projects.selectProject(projectId);
    } catch (error: unknown) {
      console.error("Failed to select a project from the project sidebar", error);
      return;
    }
    if (projects.selectedProjectId !== projectId) return;
    close();
    onProjectSelected?.();
  }

  const projectDraftError = $derived.by((): string | null => {
    if (draft.kind !== "project" || draft.phase === "saving") return null;
    const groupId = projectListGroupId(draft.listKey);
    const nameKey = projectNameKey(draft.name);
    const taken = isProjectNameTaken(projects.projects, groupId, draft.name)
      || (nameKey !== "" && draft.refusedNameKey === nameKey);
    if (taken) {
      return groupId === null
        ? t("projects.navigator.ungroupedProjectNameTaken")
        : t("projects.navigator.projectNameTaken");
    }
    return draft.phase === "failed" ? t("projects.navigator.projectCreateFailed") : null;
  });

  async function submitGroup(): Promise<void> {
    if (draft.kind !== "group" || draft.phase === "saving") return;
    const name = draft.name.trim();
    if (!name) return;
    draft.phase = "saving";
    const saving = draft;
    try {
      await draftPictures.submit("group", ({ color, ...picture }) => projects.addGroup(name, color, picture));
    } catch (error: unknown) {
      console.error("Failed to create a group from the project sidebar", error);
      if (draft === saving) draft.phase = "failed";
      return;
    }
    if (draft === saving) closeDraft();
  }

  async function submitProject(): Promise<void> {
    if (draft.kind !== "project" || draft.phase === "saving") return;
    const name = draft.name.trim();
    const groupId = projectListGroupId(draft.listKey);
    const nameKey = projectNameKey(name);
    if (!name || isProjectNameTaken(projects.projects, groupId, name) || draft.refusedNameKey === nameKey) return;
    draft.phase = "saving";
    const saving = draft;
    try {
      await draftPictures.submit("project", ({ color, ...picture }) => projects.addProject(groupId, name, color, picture));
    } catch (error: unknown) {
      const taken = isProjectNameTakenError(error);
      if (!taken) console.error("Failed to create a project from the project sidebar", error);
      if (draft === saving) {
        draft.phase = taken ? "editing" : "failed";
        if (taken) draft.refusedNameKey = nameKey;
      }
      return;
    }
    // The store selects the new project, so the view follows it even when the sidebar was closed meanwhile.
    if (draft === saving) close();
    onProjectSelected?.();
  }

  /** Scrolls the open project into view, without moving anything outside the list, and again whenever it changes. */
  function revealSelected(list: HTMLElement): void {
    if (!projects.loaded || projects.selectedProjectId === null) return;
    const row = list.querySelector('[aria-current="true"]')?.getBoundingClientRect();
    if (!row) return;
    const view = list.getBoundingClientRect();
    if (row.bottom > view.bottom) list.scrollTop += row.bottom - view.bottom + list.clientHeight / 2;
    else if (row.top < view.top) list.scrollTop += row.top - view.top - list.clientHeight / 2;
  }
</script>

<MobileSidebarPanel
  {open}
  title={t("projects.navigator.pickerLabel")}
  searchLabel={t("calendar.eventPanel.searchProjects")}
  clearSearchLabel={t("projects.navigator.clearSearch")}
  {swipeOpens}
  lazy={!swipeOpens}
  bind:query
  onOpen={() => { open = true; }}
  onClose={close}
>
  <div class="explorer-sidebar explorer-touch explorer-panel flex min-h-0 flex-1 flex-col" data-project-sidebar>
    <div class="explorer-toolbar">
      <SidebarOrderMenu
        order={preferences.projectsSidebarOrder}
        label={t("projects.navigator.sortGroupsAndProjects")}
        buttonClass="explorer-icon"
        activeClass="explorer-icon-active"
        iconSize={ACTION_ICON_SIZE}
        iconStrokeWidth={ICON_STROKE_WIDTH}
        menuZIndexClass="z-90"
        onSelect={(order) => { if (order) preferences.setProjectsSidebarOrder(order); }}
      />
      <button
        type="button"
        class="explorer-icon"
        aria-label={projects.showInactiveProjects ? t("projects.navigator.hideInactive") : t("projects.navigator.showInactive")}
        onclick={() => { projects.showInactiveProjects = !projects.showInactiveProjects; }}
      >
        {#if projects.showInactiveProjects}
          <EyeOff size={ACTION_ICON_SIZE} aria-hidden="true" />
        {:else}
          <Eye size={ACTION_ICON_SIZE} aria-hidden="true" />
        {/if}
      </button>
      <button
        type="button"
        class="explorer-icon"
        aria-label={t("calendar.eventPanel.newGroup")}
        onclick={() => { query = ""; openDraft({ kind: "group", name: "", phase: "editing" }); }}
      >
        <FolderPlus size={ACTION_ICON_SIZE} aria-hidden="true" />
      </button>
    </div>
    {#if draft.kind === "group"}
      <div class="shrink-0 px-2 py-1">
        <ProjectCreateForm
          bind:name={draft.name}
          picture={draftPictures.get("group")}
          onPictureChange={(picture) => draftPictures.set("group", picture)}
          placeholder={t("projects.navigator.groupNamePlaceholder")}
          mobileLayout
          iconStrokeWidth={ICON_STROKE_WIDTH}
          error={draft.phase === "failed" ? t("projects.navigator.groupSaveFailed") : null}
          onSubmit={() => void submitGroup()}
          onCancel={closeDraft}
        />
      </div>
    {/if}
    <div
      use:scrollOverflowAction
      {@attach revealSelected}
      class="hide-scrollbar min-h-0 flex-1 overflow-y-auto overscroll-contain px-2 pb-2"
    >
      {#if projects.loading && !projects.loaded}
        <Loading layout="rows" rows={3} label={t("projects.loading")} />
      {:else if projects.loadError}
        <Notice class="mx-1" message={t("projects.loadFailed")} copy={projects.loadError} onRetry={() => projects.load()} />
      {:else if lists.length === 0}
        <p class="px-2 py-2 text-muted-foreground">{t("calendar.eventPanel.noProjectsFound")}</p>
      {:else}
        {#each lists as list (list.key)}
          {@const group = list.group}
          {@const listName = group?.name ?? t("projects.navigator.noGroup")}
          {@const collapsed = isCollapsed(list)}
          <section class="mb-2" aria-label={listName} {@attach group && groupDrag.item(group.id)}>
            <div class="flex items-center">
              <h3 class="explorer-section-title flex min-w-0 flex-1 text-muted-foreground select-none">
                <button
                  type="button"
                  class="flex min-w-0 flex-1 items-center gap-2 px-2 text-left text-inherit"
                  aria-label={collapsed ? t("projects.actions.expandSection", listName) : t("projects.actions.collapseSection", listName)}
                  aria-expanded={!collapsed}
                  disabled={searchActive}
                  onpointerdown={group ? (event) => groupDrag.pointerDown(event, group.id) : undefined}
                  onclick={() => void setCollapsed(list, !collapsed)}
                >
                  {#if group}<ProjectAvatar place={group} size={ACTION_ICON_SIZE} class="shrink-0" />{/if}
                  <span class="min-w-0 truncate" dir="auto" use:overflowTooltip={listName}>{listName}</span>
                  {#if !searchActive}
                    {#if collapsed}<ChevronRight aria-hidden="true" />{:else}<ChevronDown aria-hidden="true" />{/if}
                  {/if}
                </button>
              </h3>
              {#if !searchActive}
                <button
                  type="button"
                  class="explorer-icon"
                  aria-label={t("calendar.eventPanel.newProject")}
                  onclick={() => {
                    openDraft({ kind: "project", listKey: list.key, name: "", phase: "editing", refusedNameKey: null });
                    if (collapsed) void setCollapsed(list, false);
                  }}
                >
                  <Plus size={ACTION_ICON_SIZE} aria-hidden="true" />
                </button>
              {/if}
            </div>
            {#if !searchActive && draft.kind === "project" && draft.listKey === list.key}
              <div class="py-1">
                <ProjectCreateForm
                  bind:name={draft.name}
                  picture={draftPictures.get("project")}
                  onPictureChange={(picture) => draftPictures.set("project", picture)}
                  placeholder={t("projects.navigator.projectNamePlaceholder")}
                  mobileLayout
                  iconStrokeWidth={ICON_STROKE_WIDTH}
                  error={projectDraftError}
                  onSubmit={() => void submitProject()}
                  onCancel={closeDraft}
                />
              </div>
            {/if}
            {#each collapsed ? [] : list.projects as project (project.id)}
              {@const selected = project.id === projects.selectedProjectId}
              <div
                class="explorer-row flex min-w-0 items-center"
                class:explorer-selected={selected}
                {@attach projectDrag.item(project.id)}
              >
                <button
                  type="button"
                  class={cn("explorer-row-label flex min-w-0 flex-1 items-center gap-2 self-stretch px-2 text-left text-inherit", group && "ps-6")}
                  aria-label={selectLabel(project, list)}
                  aria-current={selected ? "true" : undefined}
                  onpointerdown={(event) => projectDrag.pointerDown(event, project.id)}
                  onclick={() => void selectProject(project.id)}
                >
                  <StarredIconBadge starred={projects.isProjectStarred(project.id)}>
                    <ProjectAvatar place={project} size={ACTION_ICON_SIZE} />
                  </StarredIconBadge>
                  <span class="min-w-0 flex-1 truncate" dir="auto" use:overflowTooltip={project.name}>{project.name}</span>
                  <ProjectLifecycleIcon status={project.status} size={ACTION_ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
                </button>
              </div>
            {/each}
          </section>
        {/each}
        {#if !searchActive}
          <SharedWithMeSection
            kinds={["project"]}
            isHere={(row) => Boolean(projects.projectById(row.rootKey))}
            onOpen={(row) => void selectProject(row.rootKey)}
          />
        {/if}
      {/if}
    </div>
  </div>
</MobileSidebarPanel>
