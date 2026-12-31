<script lang="ts" module>
  import type FolderIcon from "@lucide/svelte/icons/folder";

  /** A Lucide icon component. */
  type WelcomeExplorerIcon = typeof FolderIcon;

  /** A row of a welcome scene's sidebar. */
  export interface WelcomeExplorerItem {
    key: string;
    label: string;
    icon: WelcomeExplorerIcon;
    /** How many folders the row is inside. */
    depth?: number;
    /** Whether the row has a chevron that unfolds the pages under it. */
    disclosure?: boolean;
    /** Whether the row is the place the page shows. */
    selected?: boolean;
    /** Whether a finger is pressing the row. */
    pressed?: boolean;
    /** The name the scene's pointer finds the row by. */
    cursor?: string;
  }

  /** The desktop rail's width and the explorer's, in pixels, as the dock sizes them at the default text size. */
  export const WELCOME_EXPLORER_RAIL_PX = 44;
  const EXPLORER_PX = 272;
  /** The most of the canvas the open explorer takes, so a narrow drawing keeps its page. */
  const EXPLORER_MAX_SHARE = 0.45;

  /** The room the desktop explorer takes on a canvas this wide when it is open as far as `expanded` says, in pixels. */
  export function welcomeExplorerWidth(canvasWidth: number, expanded: number): number {
    const open = Math.min(EXPLORER_PX, canvasWidth * EXPLORER_MAX_SHARE);
    return WELCOME_EXPLORER_RAIL_PX + (open - WELCOME_EXPLORER_RAIL_PX) * expanded;
  }
</script>

<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ChevronsLeft from "@lucide/svelte/icons/chevrons-left";
  import ChevronsRight from "@lucide/svelte/icons/chevrons-right";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import { WELCOME_EXPLORER_COLLAPSE_TARGET, WELCOME_EXPLORER_EXPAND_TARGET } from "$lib/vault/welcome-sidebar";
  import { cn } from "$lib/utils";

  /**
   * The sidebar of a welcome scene's Chat or Notes: the phone drawer's contents, or with `canvasWidth` the desktop
   * explorer docked beside the page, which opens from its rail.
   */
  let {
    items,
    searchLabel,
    heading,
    emptySections = [],
    tools = [],
    canvasWidth,
    expanded = 0,
    hovered = () => false,
    searchHeight,
  }: {
    items: readonly WelcomeExplorerItem[];
    searchLabel: string;
    /** The section the rows are under, when the sidebar has sections. */
    heading?: string;
    /** The sections without rows, whose headings follow the rows. */
    emptySections?: readonly { key: string; label: string }[];
    /** The toolbar's buttons, which take the place of the desktop search field and sit under the phone's. */
    tools?: readonly WelcomeExplorerIcon[];
    /** The desktop canvas's width in pixels; left out on a phone. */
    canvasWidth?: number;
    /** How far the desktop explorer has opened from its rail, from 0 to 1. */
    expanded?: number;
    /** Whether the named part is under the desktop pointer. */
    hovered?: (name: string) => boolean;
    /** The phone search row's height in pixels, which matches the scene's top bar. */
    searchHeight?: number;
  } = $props();

  const ICON_STROKE_WIDTH = 1.5;
  const phone = $derived(canvasWidth === undefined);
  /** A section heading's buttons are as large as a desktop action, or as tall as a phone row. */
  const headingActionSize = $derived(phone ? "size-(--explorer-row-height)" : "size-(--explorer-action-size)");
  /** The part of the way from the rail over which the rail's button fades. */
  const RAIL_FADE = 0.4;
  const railShown = $derived(Math.max(0, 1 - expanded / RAIL_FADE));
</script>

{#snippet sectionHeading(label: string)}
  <div class="section-heading flex items-center pl-2 text-muted-foreground">
    <span class="flex min-w-0 flex-1 items-center gap-[0.2rem] pr-2">
      <span class="min-w-0 truncate">{label}</span>
      <ChevronDown />
    </span>
    <span class={cn("flex shrink-0 items-center justify-center", headingActionSize)}><Plus /></span>
    <span class={cn("flex shrink-0 items-center justify-center", headingActionSize, phone && "mr-(--explorer-row-action-end-inset)")}><EllipsisVertical /></span>
  </div>
{/snippet}

{#snippet rows()}
  {#if heading}{@render sectionHeading(heading)}{/if}
  {#each items as item (item.key)}
    <div
      data-cursor={item.cursor}
      data-scene-hover={`explorer:${item.key}`}
      class={cn("explorer-row flex min-w-0 items-center text-foreground", item.selected && "explorer-selected")}
      style:margin-left={item.depth ? `${item.depth * 0.875}rem` : undefined}
      style:background={!item.selected && (item.pressed || hovered(`explorer:${item.key}`)) ? "var(--explorer-row-highlight)" : undefined}
    >
      {#if item.disclosure}
        <span class="explorer-row-disclosure flex shrink-0 items-center justify-center text-muted-foreground"><ChevronRight size={13} /></span>
      {/if}
      <span class={cn("explorer-row-label flex min-h-(--explorer-row-height) min-w-0 flex-1 items-center gap-1.5 text-[0.866667rem]", item.disclosure ? "pr-1" : "px-2")}>
        <item.icon class="explorer-row-icon" strokeWidth={ICON_STROKE_WIDTH} />
        <span class="min-w-0 flex-1 truncate">{item.label}</span>
      </span>
      {#if !phone}
        <!-- The actions button keeps its room while it is hidden, as the sidebar's does. A phone opens the actions with a long press. -->
        <span class="explorer-row-trailing">
          <span class="explorer-icon explorer-row-action" style:opacity={hovered(`explorer:${item.key}`) ? 1 : 0}><EllipsisVertical /></span>
        </span>
      {/if}
    </div>
  {/each}
  {#each emptySections as section (section.key)}
    <div class="mt-2">{@render sectionHeading(section.label)}</div>
  {/each}
{/snippet}

{#snippet toolbarTools()}
  {#each tools as Tool, index (index)}
    <span class="explorer-icon"><Tool class="size-4" strokeWidth={ICON_STROKE_WIDTH} /></span>
  {/each}
{/snippet}

{#if canvasWidth === undefined}
  <div class="explorer-chrome flex min-h-0 flex-1 flex-col">
    <div class="flex shrink-0 items-center pr-(--mobile-chrome-inset) pl-2" style:height={searchHeight === undefined ? undefined : `${searchHeight}px`}>
      <span class="flex h-10 min-w-0 flex-1 items-center gap-2 rounded-full bg-accent/55 pr-3.5 pl-3.5">
        <Search size={18} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0 opacity-60" />
        <span class="min-w-0 truncate font-medium text-muted-foreground">{searchLabel}</span>
      </span>
    </div>
    <div class={cn("explorer-sidebar explorer-touch explorer-panel flex min-h-0 flex-1 flex-col", tools.length === 0 && "explorer-panel-rows-first")}>
      {#if tools.length > 0}
        <div class="explorer-toolbar">{@render toolbarTools()}</div>
      {/if}
      <div class="min-h-0 flex-1 overflow-hidden px-2 pb-2">{@render rows()}</div>
    </div>
  </div>
{:else}
  <div class="explorer-chrome relative shrink-0 overflow-hidden" style:width={`${welcomeExplorerWidth(canvasWidth, expanded)}px`}>
    <div class={cn("explorer-sidebar flex h-full flex-col", expanded === 0 && "invisible")} style:width={`${welcomeExplorerWidth(canvasWidth, 1)}px`}>
      <div class="explorer-toolbar">
        {#if tools.length === 0}
          <span class="field explorer-search flex min-w-0 flex-1 items-center gap-1.5 text-muted-foreground">
            <Search size={14} strokeWidth={ICON_STROKE_WIDTH} class="shrink-0" />
            <span class="explorer-row-label min-w-0 truncate">{searchLabel}</span>
          </span>
        {/if}
        {@render toolbarTools()}
        <span
          data-cursor={WELCOME_EXPLORER_COLLAPSE_TARGET}
          data-scene-hover={WELCOME_EXPLORER_COLLAPSE_TARGET}
          class={cn("explorer-icon ml-auto", hovered(WELCOME_EXPLORER_COLLAPSE_TARGET) && "explorer-icon-active")}
        >
          <ChevronsLeft class="size-4" strokeWidth={ICON_STROKE_WIDTH} />
        </span>
      </div>
      <div class="min-h-0 flex-1 overflow-hidden px-2 pb-2">{@render rows()}</div>
    </div>
    {#if railShown > 0}
      <div class="explorer-sidebar absolute inset-y-0 left-0" style:width={`${WELCOME_EXPLORER_RAIL_PX}px`} style:opacity={railShown}>
        <div class="explorer-toolbar justify-center">
          <span
            data-cursor={WELCOME_EXPLORER_EXPAND_TARGET}
            data-scene-hover={WELCOME_EXPLORER_EXPAND_TARGET}
            class={cn("explorer-icon", hovered(WELCOME_EXPLORER_EXPAND_TARGET) && "explorer-icon-active")}
          >
            <ChevronsRight class="size-4" strokeWidth={ICON_STROKE_WIDTH} />
          </span>
        </div>
      </div>
    {/if}
  </div>
{/if}
