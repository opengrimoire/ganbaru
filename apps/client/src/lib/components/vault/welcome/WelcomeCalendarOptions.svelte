<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Settings from "@lucide/svelte/icons/settings";
  import X from "@lucide/svelte/icons/x";
  import type { EventColor } from "$lib/calendar/types";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { WELCOME_PLACE_COLORS } from "$lib/vault/welcome-places";

  /**
   * The Calendar options of a welcome scene, drawn as the Calendar draws them: every project under its group with the
   * button that opens its event defaults, then the calendars. A desktop shows them in a panel under the toolbar's options
   * button; a phone shows them in a bottom sheet over the dimmed Calendar. They cover the nearest positioned parent.
   */
  let {
    phone,
    top = 0,
    rise = 1,
    hovered = null,
    settingsCursor,
    closeCursor,
  }: {
    /** Whether to draw the phone's sheet instead of the desktop panel. */
    phone: boolean;
    /** Where the desktop panel starts, in pixels from the parent's top. */
    top?: number;
    /** How far the phone's sheet has risen, from 0 to 1. */
    rise?: number;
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

{#snippet rows()}
  <p class="menu-label">{t("calendar.toolbar.projects")}</p>
  {#each lists as { group, projects } (group.id)}
    <span class="menu-item">
      {@render checked()}
      <ProjectAvatar place={group} size={AVATAR_SIZE} class="shrink-0" />
      <span class="min-w-0 truncate font-medium">{group.name}</span>
    </span>
    {#each projects as project (project.id)}
      {@const settingsHovered = project.id === NOVEL_ID && hovered === settingsCursor}
      <span class={cn("menu-item gap-0 p-0 ps-5", settingsHovered && "bg-accent")}>
        <span class="flex min-w-0 flex-1 items-center gap-1.5 self-stretch px-2">
          {@render checked()}
          <ProjectAvatar place={project} size={AVATAR_SIZE} class="shrink-0" />
          <span class="min-w-0 truncate">{project.name}</span>
        </span>
        <span
          data-cursor={project.id === NOVEL_ID ? settingsCursor : undefined}
          class={cn(
            "relative flex shrink-0 items-center justify-center self-stretch rounded-floating-item",
            phone ? "w-12" : "w-8",
            settingsHovered ? "bg-foreground/10 text-foreground" : "text-muted-foreground",
          )}
        >
          <Settings size={ROW_ICON_SIZE} />
        </span>
      </span>
    {/each}
  {/each}
  <span class="menu-item">
    {@render checked()}
    <span class="min-w-0 truncate">{t("calendar.toolbar.withoutProject")}</span>
  </span>
  <div class="menu-separator"></div>
  <p class="menu-label">{t("calendar.toolbar.calendars")}</p>
  <span class="menu-item">
    {@render checked()}
    <span class="min-w-0 truncate">{LOCAL_CALENDAR_NAME}</span>
  </span>
  <span class="menu-item text-muted-foreground">
    <Settings size={ROW_ICON_SIZE} />
    <span class="min-w-0 truncate">{t("calendar.toolbar.manageCalendars")}</span>
  </span>
{/snippet}

{#if phone}
  <div class="absolute inset-0 z-50 flex flex-col justify-end">
    <div class="absolute inset-0 bg-(--sheet-backdrop) will-change-[opacity]" style:opacity={rise}></div>
    <!-- What stays of the dimmed Calendar above the sheet, where a tap closes it. -->
    <span data-cursor={closeCursor} class="relative min-h-10 flex-1 shrink-0"></span>
    <div
      class="options-sheet surface-floating relative flex min-h-0 flex-col overflow-hidden rounded-t-sheet rounded-b-none"
      style:transform={rise < 1 ? `translateY(${(1 - rise) * 100}%)` : undefined}
    >
      <div class="shrink-0 pt-3"></div>
      <span class="shrink-0 truncate px-4 pt-1 pb-1 font-semibold">{t("calendar.toolbar.options")}</span>
      <div class="surface-floating-body flex min-h-0 flex-col overflow-hidden">{@render rows()}</div>
    </div>
  </div>
{:else}
  <div
    class="surface-floating absolute right-3 z-50 flex w-80 max-w-[calc(100%-1.5rem)] flex-col overflow-hidden"
    style:top={`${top}px`}
    style:max-height={`calc(100% - ${top}px - 0.5rem)`}
  >
    <div class="flex shrink-0 items-center gap-1 border-b border-border px-2 py-1.5">
      <span class="min-w-0 flex-1 truncate px-1 font-medium">{t("calendar.toolbar.options")}</span>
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
    <div class="min-h-0 overflow-hidden p-1.5">{@render rows()}</div>
  </div>
{/if}

<style>
  /* A phone's bottom sheet spans the screen width, and its rows take the note text size, a full touch height, and the note text side margin, as the bottom sheet draws them. */
  .options-sheet {
    max-width: none;
    border-inline: 0;
    --panel-font-size: var(--paragraph-font-size);
    --panel-detail-font-size: calc(var(--paragraph-font-size) * 0.875);
    --panel-row-height: 3rem;
    font-size: var(--panel-font-size);
  }

  .options-sheet :global(.surface-floating-body) {
    padding-inline: 0.75rem;
  }

  .options-sheet :global(.menu-item) {
    gap: 0.875rem;
  }

  .options-sheet :global(.menu-item > svg) {
    width: 1.25rem;
    height: 1.25rem;
  }
</style>
