<script lang="ts">
  import type { Snippet } from "svelte";
  import CalendarIcon from "@lucide/svelte/icons/calendar";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import Feather from "@lucide/svelte/icons/feather";
  import Plus from "@lucide/svelte/icons/plus";
  import { COMPACT_IDENTITY_ICON_SIZE, COMPACT_IDENTITY_ICON_STROKE_WIDTH } from "$lib/icon-sizing";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { workspaceTabKindLabel } from "$lib/workspace-tabs/presentation";

  /**
   * A phone welcome scene's top bar, drawn as the phone shell draws it: the address of the open tab, which is the
   * Calendar or a place in the Novel project, then the new tab button, the open tab count, and the menu that holds Focus,
   * Quick notes, Music, sync, and Settings. The count carries `tabsCursor` for the
   * scene's touch; the menu carries `menuCursor`, since a scene taps it to reach one of the menu's panels.
   */
  let {
    height,
    identity,
    identityOpacity = 1,
    tabCount = 1,
    tabsCursor,
    menuCursor,
    ring,
    ringOpen = false,
    quickNotesOpen = false,
    musicOpen = false,
  }: {
    /** The bar's height in pixels. */
    height: number;
    /** What the tab shows: the Calendar, or a place in the Novel project. */
    identity: "calendar" | "project";
    /** How far the address shows, from 0 to 1, as one tab gives way to another. */
    identityOpacity?: number;
    /** How many tabs the count shows. */
    tabCount?: number;
    /** The touch name of the tab count, when the scene taps it. */
    tabsCursor?: string;
    /** The touch name of the menu button, when the scene taps it. */
    menuCursor?: string;
    /** The running Focus ring, drawn as the menu button's badge. */
    ring?: Snippet;
    /** Whether the Focus menu is open from the bar's menu. */
    ringOpen?: boolean;
    quickNotesOpen?: boolean;
    musicOpen?: boolean;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;

  /** The top bar's icon size and stroke, as the phone shell draws them. */
  const ICON_SIZE = 20;
  const ICON_STROKE_WIDTH = 1.8;
  const BUTTON_CLASS = "grid size-10 shrink-0 place-items-center rounded-full text-muted-foreground";
  const menuOpen = $derived(ringOpen || quickNotesOpen || musicOpen);
</script>

<div class="flex shrink-0 items-center gap-0.5 bg-(--cal-bg) pr-1 pl-2 text-foreground" style:height={`${height}px`}>
  <span
    class="flex h-9 min-w-0 flex-1 items-center gap-2 rounded-full bg-accent/55 px-3 text-sm"
    style:opacity={identityOpacity < 1 ? identityOpacity : undefined}
  >
    <span class="grid size-5 shrink-0 place-items-center">
      {#if identity === "calendar"}
        <CalendarIcon size={COMPACT_IDENTITY_ICON_SIZE} strokeWidth={COMPACT_IDENTITY_ICON_STROKE_WIDTH} />
      {:else}
        <Feather size={COMPACT_IDENTITY_ICON_SIZE} strokeWidth={COMPACT_IDENTITY_ICON_STROKE_WIDTH} />
      {/if}
    </span>
    <span class="min-w-0 truncate">{identity === "calendar" ? workspaceTabKindLabel("calendar", t) : t("vaultSetup.projects.project")}</span>
  </span>
  <span class={BUTTON_CLASS}><Plus size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
  <span class={BUTTON_CLASS}>
    <span
      data-cursor={tabsCursor}
      class="grid size-5.5 place-items-center rounded-md border-2 border-current text-[0.6875rem] leading-none font-semibold text-foreground tabular-nums"
    >
      {formatNumber(localization.locale, tabCount)}
    </span>
  </span>
  <span class={cn(BUTTON_CLASS, menuOpen && "bg-accent/70 text-foreground")}>
    <span data-cursor={menuCursor} class="relative grid size-8 place-items-center">
      <EllipsisVertical size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
      {#if ring}
        <span class="absolute -top-0.5 -right-0.5 grid size-3.5 place-items-center overflow-hidden rounded-full bg-(--cal-bg)">
          <span class="scale-[0.6]">{@render ring()}</span>
        </span>
      {/if}
    </span>
  </span>
</div>
