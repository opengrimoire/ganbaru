<!--
  @component
  What the Calendar options panel lists: every calendar with its visibility, then every group and project, and the events
  without a project, each with its visibility and a button to its event defaults. A project's own Calendar lists that project's defaults and the calendars only.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import CalendarCog from "@lucide/svelte/icons/calendar-cog";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Plus from "@lucide/svelte/icons/plus";
  import Settings from "@lucide/svelte/icons/settings";
  import { calendarDisplayName } from "$lib/calendar/display";
  import { NO_EVENT_PLACE } from "$lib/calendar/event-place";
  import { calendarProjectShown } from "$lib/calendar/project-visibility";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import type { CalendarImport } from "$lib/components/settings/sections/calendar-import.svelte";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { buildProjectLists, type ProjectList } from "$lib/projects/lists";
  import type { EventDefaultsTarget } from "$lib/projects/event-defaults";
  import type { Project, ProjectGroup } from "$lib/projects/types";
  import { getCalendarProjects } from "$lib/stores/calendar-projects.svelte";
  import { getCalendars } from "$lib/stores/calendars.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { overflowTooltip } from "$lib/utils/overflow-tooltip";

  let {
    projectId,
    calendarImport,
    covered = false,
    onOpenDefaults,
  }: {
    /** The project this Calendar is scoped to, or null for the main Calendar. */
    projectId: string | null;
    calendarImport: CalendarImport;
    /**
     * Whether a dialog covers the rows. They then show no highlight, because a browser keeps the hover of the pressed
     * row until the pointer moves.
     */
    covered?: boolean;
    onOpenDefaults: (target: EventDefaultsTarget) => void;
  } = $props();

  const AVATAR_SIZE = 16;

  const { t } = getLocalization();
  const projects = useProjects();
  const calendars = getCalendars();
  const calendarProjects = getCalendarProjects();

  /** The projects hidden when the panel opened, so an inactive one stays listed after it is shown again. */
  const hiddenAtOpen = untrack(() => calendarProjects.hidden.projectIds);
  const lists = $derived(
    buildProjectLists(projects.visibleGroups(), (groupId) =>
      projects.projectsForGroupIncludingInactive(groupId)
        .filter((project) => project.status === "active" || hiddenAtOpen.has(project.id)),
    ).filter((list) => list.group !== null || list.projects.length > 0),
  );
  const grouped = $derived(lists.some((list) => list.group !== null));
  const scopedProject = $derived(projectId === null ? undefined : projects.projectById(projectId));

  function shown(placeId: string): boolean {
    return calendarProjectShown(calendarProjects.hidden, placeId);
  }

  /** The ids a list's checkbox shows or hides: its projects, and its group for the events assigned to the group itself. */
  function listPlaceIds(list: ProjectList<Project>): string[] {
    const projectIds = list.projects.map((project) => project.id);
    return list.group ? [list.group.id, ...projectIds] : projectIds;
  }
</script>

<!-- An avatar sits closer to its name than to the checkbox, so both read as one label. -->
{#snippet place(avatar: Project | ProjectGroup | null, name: string)}
  <span class="flex min-w-0 items-center gap-1.5 pointer-coarse:gap-2">
    {#if avatar}<ProjectAvatar place={avatar} size={AVATAR_SIZE} class="shrink-0" />{/if}
    <span class="min-w-0 truncate" dir="auto" use:overflowTooltip={name}>{name}</span>
  </span>
{/snippet}

{#snippet defaultsButton(label: string, target: EventDefaultsTarget)}
  <button
    type="button"
    class="defaults-button collection-settings-control flex w-8 shrink-0 items-center justify-center self-stretch rounded-floating-item text-muted-foreground hover:bg-foreground/10 hover:text-foreground pointer-coarse:w-12"
    title={label}
    aria-label={label}
    onclick={() => onOpenDefaults(target)}
  >
    <Settings size={14} aria-hidden="true" />
  </button>
{/snippet}

<div class={["contents", covered && "covered"]}>
  {#if scopedProject}
    <button type="button" class="menu-item" onclick={() => onOpenDefaults({ kind: "project", id: scopedProject.id })}>
      <CalendarCog size={14} aria-hidden="true" />
      <span class="min-w-0 truncate">{t("calendar.toolbar.eventDefaults")}</span>
    </button>
  {/if}

  <p class="menu-label first:pt-0">{t("calendar.toolbar.calendars")}</p>
  {#each calendars.list as calendar (calendar.id)}
    {@const displayName = calendarDisplayName(calendar)}
    <label class="menu-item cursor-pointer">
      <Checkbox checked={calendar.visible} onChange={() => calendars.toggleVisibility(calendar.id)} />
      <span class="min-w-0 truncate" dir="auto" use:overflowTooltip={displayName}>{displayName}</span>
      {#if calendar.readOnly}
        <span class="ml-auto shrink-0 text-panel-detail text-muted-foreground">{t("calendar.toolbar.readOnly")}</span>
      {/if}
    </label>
  {/each}
  <button type="button" class="menu-item" aria-disabled={calendarImport.busy} onclick={() => void calendarImport.start()}>
    {#if calendarImport.busy}
      <LoaderCircle size={14} class="animate-spin motion-reduce:animate-none" aria-hidden="true" />
    {:else}
      <Plus size={14} aria-hidden="true" />
    {/if}
    <span class="min-w-0 truncate">{calendarImport.label}</span>
  </button>
  {#if calendarImport.warnings.length > 0}
    <section class="px-2 py-1 text-panel-detail text-muted-foreground">
      <h3 class="font-medium">{t("settings.calendars.importWarnings")}</h3>
      <ul class="mt-1 list-disc space-y-1 ps-4">
        {#each calendarImport.warnings as warning (warning)}<li>{warning}</li>{/each}
      </ul>
    </section>
  {/if}

  {#if projectId === null}
    <p class="menu-label">{t("calendar.toolbar.projects")}</p>
    {#each lists as list (list.key)}
      {@const listName = list.group?.name ?? t("projects.navigator.noGroup")}
      {@const placeIds = listPlaceIds(list)}
      {@const shownCount = placeIds.filter(shown).length}
      {#if grouped}
        <div class="menu-item gap-0 p-0">
          <label class="flex min-w-0 flex-1 cursor-pointer items-center gap-(--menu-item-gap) self-stretch px-2">
            <Checkbox
              checked={shownCount === placeIds.length}
              indeterminate={shownCount > 0 && shownCount < placeIds.length}
              onChange={() => calendarProjects.setProjectsShown(placeIds, shownCount < placeIds.length)}
            />
            {@render place(list.group, listName)}
          </label>
          {#if list.group}
            {@render defaultsButton(t("projects.settings.defaultsTitle", list.group.name), { kind: "group", id: list.group.id })}
          {/if}
        </div>
      {/if}
      {#each list.projects as project (project.id)}
        <div class="menu-item gap-0 p-0 {grouped ? 'ps-5' : ''}">
          <label class="flex min-w-0 flex-1 cursor-pointer items-center gap-(--menu-item-gap) self-stretch px-2">
            <Checkbox checked={shown(project.id)} onChange={(next) => calendarProjects.setProjectsShown([project.id], next)} />
            {@render place(project, project.name)}
          </label>
          {@render defaultsButton(t("projects.settings.defaultsTitle", project.name), { kind: "project", id: project.id })}
        </div>
      {/each}
    {/each}
    <div class="menu-item gap-0 p-0">
      <label class="flex min-w-0 flex-1 cursor-pointer items-center gap-(--menu-item-gap) self-stretch px-2">
        <Checkbox checked={!calendarProjects.hidden.withoutProject} onChange={(next) => calendarProjects.setWithoutProjectShown(next)} />
        <span class="min-w-0 truncate">{t("calendar.toolbar.withoutProject")}</span>
      </label>
      {@render defaultsButton(t("projects.settings.defaultsWithoutProjectTitle"), NO_EVENT_PLACE)}
    </div>
  {/if}
</div>

<style>
  .covered :global(.menu-item),
  .covered .defaults-button {
    background-color: transparent;
  }

  .covered .defaults-button {
    color: var(--muted-foreground);
  }
</style>
