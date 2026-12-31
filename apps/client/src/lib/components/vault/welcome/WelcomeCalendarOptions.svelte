<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Plus from "@lucide/svelte/icons/plus";
  import Settings from "@lucide/svelte/icons/settings";
  import X from "@lucide/svelte/icons/x";
  import type { EventColor } from "$lib/calendar/types";
  import { CALENDAR_OPTIONS_DIALOG } from "$lib/components/calendar/calendar-options-dialog";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { WELCOME_PLACE_COLORS } from "$lib/vault/welcome-places";

  /**
   * The Calendar options of a welcome scene, drawn as the Calendar draws them: every calendar, then every group with its
   * projects, each with the button that opens its event defaults. A desktop shows them in a panel under the toolbar's options
   * button; a phone shows them in a centered dialog over the dimmed Calendar. They cover the nearest positioned parent.
   */
  let {
    phone,
    top = 0,
    hovered = null,
    settingsCursor,
    closeCursor,
  }: {
    /** Whether to draw the phone's dialog instead of the desktop panel. */
    phone: boolean;
    /** Where the desktop panel starts, in pixels from the parent's top. */
    top?: number;
    /** The name of what the scene's pointer rests on. */
    hovered?: string | null;
    /** The names the scene's pointer finds the Novel project's settings button and what closes the options by. */
    settingsCursor: string;
    closeCursor: string;
  } = $props();

  interface Place {
    id: string;
    name: string;
    color: EventColor;
  }

  const { t } = getLocalization();
  const AVATAR_SIZE = 16;
  const ROW_ICON_SIZE = 14;
  const CHECK_SIZE = 11;
  const CHECK_STROKE_WIDTH = 2.5;
  /** The name of the calendar every new vault starts with. */
  const LOCAL_CALENDAR_NAME = "Ganbaru";
  const NOVEL_ID = "novel";

  const lists = $derived<readonly { group: Place; projects: readonly Place[] }[]>([
    {
      group: { id: "university", name: t("vaultSetup.film.universityGroup"), color: WELCOME_PLACE_COLORS.university },
      projects: [
        { id: "thesis", name: t("vaultSetup.film.thesisProject"), color: WELCOME_PLACE_COLORS.thesis },
        { id: "assignments", name: t("vaultSetup.film.assignmentsProject"), color: WELCOME_PLACE_COLORS.assignments },
      ],
    },
    {
      group: { id: "personal", name: t("vaultSetup.film.personalGroup"), color: WELCOME_PLACE_COLORS.personal },
      projects: [{ id: NOVEL_ID, name: t("vaultSetup.projects.project"), color: WELCOME_PLACE_COLORS.novel }],
    },
  ]);
</script>

{#snippet checked()}
  <span class="grid size-4 shrink-0 place-items-center rounded-sm border border-primary bg-primary text-primary-foreground pointer-coarse:size-5">
    <Check size={CHECK_SIZE} strokeWidth={CHECK_STROKE_WIDTH} />
  </span>
{/snippet}

{#snippet label(place: Place)}
  <span class={cn("flex min-w-0 items-center", phone ? "gap-2" : "gap-1.5")}>
    <ProjectAvatar {place} size={AVATAR_SIZE} class="shrink-0" />
    <span class="min-w-0 truncate">{place.name}</span>
  </span>
{/snippet}

{#snippet rows()}
  <p class="menu-label first:pt-0">{t("calendar.toolbar.calendars")}</p>
  <span class="menu-item">
    {@render checked()}
    <span class="min-w-0 truncate">{LOCAL_CALENDAR_NAME}</span>
  </span>
  <span class="menu-item">
    <Plus size={ROW_ICON_SIZE} />
    <span class="min-w-0 truncate">{t("settings.calendars.importCalendar")}</span>
  </span>
  <p class="menu-label">{t("calendar.toolbar.projects")}</p>
  {#each lists as { group, projects } (group.id)}
    {@render placeRow(group, false)}
    {#each projects as project (project.id)}
      {@render placeRow(project, true)}
    {/each}
  {/each}
  {@render placeRow(null, false)}
{/snippet}

<!-- A project, a group, or the events without a project, with the button that opens its event defaults. -->
{#snippet placeRow(place: Place | null, indented: boolean)}
  {@const cursor = place?.id === NOVEL_ID ? settingsCursor : undefined}
  {@const settingsHovered = cursor !== undefined && hovered === cursor}
  <span class={cn("menu-item gap-0 p-0", indented && "ps-5", settingsHovered && "bg-accent")}>
    <span class="flex min-w-0 flex-1 items-center gap-(--menu-item-gap) self-stretch px-2">
      {@render checked()}
      {#if place}
        {@render label(place)}
      {:else}
        <span class="min-w-0 truncate">{t("calendar.toolbar.withoutProject")}</span>
      {/if}
    </span>
    <span
      data-cursor={cursor}
      class={cn(
        "relative flex shrink-0 items-center justify-center self-stretch rounded-floating-item",
        phone ? "w-12" : "w-8",
        settingsHovered ? "bg-foreground/10 text-foreground" : "text-muted-foreground",
      )}
    >
      <Settings size={ROW_ICON_SIZE} />
    </span>
  </span>
{/snippet}

{#if phone}
  <div class="absolute inset-0 z-50 flex items-center justify-center p-4">
    <div class="surface-backdrop absolute inset-0"></div>
    <!-- A small screen shows as much of the options as fits, so the rows the finger taps stay in view. -->
    <div class={cn("surface-dialog relative w-full", CALENDAR_OPTIONS_DIALOG.surface, "max-h-full")}>
      <div class={CALENDAR_OPTIONS_DIALOG.header}>
        <span class={CALENDAR_OPTIONS_DIALOG.title}>{t("calendar.toolbar.options")}</span>
        <span data-cursor={closeCursor} class={cn("relative", CALENDAR_OPTIONS_DIALOG.close)}><X class="size-5" /></span>
      </div>
      <div class={cn("overflow-hidden", CALENDAR_OPTIONS_DIALOG.rows)}>{@render rows()}</div>
    </div>
  </div>
{:else}
  <div
    class="surface-floating absolute right-3 z-50 flex w-80 max-w-[calc(100%-1.5rem)] flex-col overflow-hidden"
    style:top={`${top}px`}
    style:max-height={`calc(100% - ${top}px - 0.5rem)`}
  >
    <div class="flex shrink-0 items-center gap-1 ps-1.5 pe-2 pt-1.5">
      <span class="min-w-0 flex-1 truncate px-2 font-medium">{t("calendar.toolbar.options")}</span>
      <span
        data-cursor={closeCursor}
        class={cn(
          "relative flex size-7 shrink-0 items-center justify-center rounded-md",
          hovered === closeCursor ? "bg-accent text-foreground" : "text-muted-foreground",
        )}
      >
        <X class="size-3.5" />
      </span>
    </div>
    <div class="min-h-0 overflow-hidden p-1.5 pt-1">{@render rows()}</div>
  </div>
{/if}
