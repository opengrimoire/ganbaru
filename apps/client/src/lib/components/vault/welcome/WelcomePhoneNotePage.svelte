<script lang="ts">
  import Book from "@lucide/svelte/icons/book";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Columns3 from "@lucide/svelte/icons/columns-3";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import ImagePlus from "@lucide/svelte/icons/image-plus";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import Mic from "@lucide/svelte/icons/mic";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import Plus from "@lucide/svelte/icons/plus";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import SmilePlus from "@lucide/svelte/icons/smile-plus";
  import Star from "@lucide/svelte/icons/star";
  import Table2 from "@lucide/svelte/icons/table-2";
  import CollectionCell from "$lib/components/collections/CollectionCell.svelte";
  import CollectionPropertyIcon from "$lib/components/collections/CollectionPropertyIcon.svelte";
  import CollectionRow from "$lib/components/collections/CollectionRow.svelte";
  import { NOTES_TABLE_ROW_GUTTER, notesTableRowTemplate } from "$lib/components/notes/database/table-layout";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { notesBlockColorStyle } from "$lib/notes/blocks/color";
  import { notesBlockMarker, notesRichTextPreviewClass } from "$lib/notes/blocks/editor-ui";
  import { NOTES_DATABASE_DEFAULT_COLUMN_WIDTH, NOTES_DATABASE_TITLE_COLUMN_WIDTH } from "$lib/notes/database/table";
  import type { NotesBlockType } from "$lib/notes/types";
  import { NOTES_CAST, NOTES_ROLE_COLORS } from "$lib/vault/welcome-notes-scene";

  /**
   * The phone's Characters page as a still, drawn as the welcome scene on Notes starts with it: its header, its first
   * lines, and its Cast database. It fills its parent.
   */
  const { t } = getLocalization();

  const HEADER_H = 40;
  const ICON_SIZE = 16;
  const ICON_STROKE_WIDTH = 1.75;
  const PAGE_ACTION_ICON_STROKE_WIDTH = 1.5;
  const BUTTON_CLASS = "mobile-chrome-button flex w-(--mobile-chrome-column) shrink-0 items-center justify-center text-foreground";
  /** A compact icon-only menu trigger, which keeps its size on a phone. */
  const ACTIONS_TRIGGER_CLASS = "inline-flex h-8 shrink-0 items-center rounded px-2 text-muted-foreground";
  const TABLE_TEMPLATE = notesTableRowTemplate([NOTES_DATABASE_TITLE_COLUMN_WIDTH, NOTES_DATABASE_DEFAULT_COLUMN_WIDTH]);

  /** The actions of a page without an icon, a cover, or comments, above its title. */
  const TITLE_ACTIONS = [
    { Icon: SmilePlus, label: "notes.addPageIcon" },
    { Icon: ImagePlus, label: "notes.addPageCover" },
    { Icon: MessageSquare, label: "notes.addComment" },
  ] as const;

  const BLOCKS: readonly { type: NotesBlockType; text: "quote" | "threads" | "bullet" }[] = [
    { type: "paragraph", text: "quote" },
    { type: "heading_2", text: "threads" },
    { type: "bulleted_list_item", text: "bullet" },
  ];
</script>

{#snippet selectionBox()}
  <span class="size-5 shrink-0 rounded-sm border border-foreground/25"></span>
{/snippet}

<div class="flex min-h-0 flex-1 flex-col overflow-hidden bg-(--cal-bg)">
  <div class="flex shrink-0 items-center gap-0 px-(--mobile-chrome-inset)" style:height={`${HEADER_H}px`}>
    <div class="flex h-12 min-w-0 flex-1 items-center gap-0">
      <span class={BUTTON_CLASS}><PanelLeft size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
      <span class={BUTTON_CLASS}><Book size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
    </div>
    <!-- A phone does not start sharing a page, so its header has no share button. -->
    {#each [Mic, Star, Ellipsis] as Icon, index (index)}
      <span class={BUTTON_CLASS}><Icon size={ICON_SIZE} strokeWidth={PAGE_ACTION_ICON_STROKE_WIDTH} /></span>
    {/each}
  </div>

  <div class="flex flex-col px-4 pt-3">
    <div class="min-w-0 pb-5">
      <div class="-ml-1.5 flex min-h-8 flex-wrap items-center gap-1.5">
        {#each TITLE_ACTIONS as action (action.label)}
          <span class="inline-flex min-h-12 max-w-full items-center gap-1.5 rounded-md px-1.5 py-1 text-[0.8rem] text-muted-foreground">
            <action.Icon class="size-3.5" />
            <span class="truncate">{t(action.label)}</span>
          </span>
        {/each}
      </div>
      <div class="notes-editor-page-title font-bold leading-[1.2] break-words">{t("vaultSetup.notes.page")}</div>
    </div>
    {#each BLOCKS as block (block.text)}
      {@const marker = notesBlockMarker(block.type)}
      <div class="flex min-w-0 items-start gap-1 py-0.5 pr-2">
        {#if marker}
          <div class="notes-editor-body-text min-w-5 shrink-0 whitespace-nowrap py-1 text-right leading-normal text-muted-foreground">{marker}</div>
        {/if}
        <div class="min-w-0 flex-1"><div class={notesRichTextPreviewClass(block.type)}>{t(`vaultSetup.notes.${block.text}`)}</div></div>
      </div>
    {/each}

    <div class="my-5 space-y-1">
      <div class="flex min-w-0 items-center gap-2 pl-1">
        <span class="flex min-h-10 min-w-0 flex-1 items-center text-[1.4rem] leading-tight font-semibold"><span class="truncate">{t("vaultSetup.notes.database")}</span></span>
        <span class={ACTIONS_TRIGGER_CLASS}><Ellipsis class="size-3.5 shrink-0" strokeWidth={ICON_STROKE_WIDTH} /></span>
      </div>
      <!-- The database toolbar: its views and the button that adds one, its settings, and New. -->
      <div class="flex min-w-0 flex-wrap items-center gap-1 py-1 text-[0.866667rem] font-medium">
        <span class="flex min-w-0 flex-1 items-center gap-1 overflow-hidden">
          <span class="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md bg-accent px-2"><Table2 class="size-4" strokeWidth={ICON_STROKE_WIDTH} />{t("notes.databaseViewTable")}</span>
          <span class="inline-flex h-8 shrink-0 items-center gap-1.5 px-2 text-muted-foreground"><Columns3 class="size-4" strokeWidth={ICON_STROKE_WIDTH} />{t("notes.databaseViewBoard")}</span>
          <span class={ACTIONS_TRIGGER_CLASS}><Plus class="size-3.5 shrink-0" strokeWidth={ICON_STROKE_WIDTH} /></span>
        </span>
        <span class="inline-flex size-8 shrink-0 items-center justify-center rounded-md text-muted-foreground"><SlidersHorizontal class="size-4" /></span>
        <span class="inline-flex shrink-0 items-center rounded-md bg-primary text-primary-foreground">
          <span class="flex min-h-8 items-center rounded-l-md px-3">{t("notes.databaseNew")}</span>
          <span class="h-5 w-px bg-primary-foreground/25"></span>
          <span class={ACTIONS_TRIGGER_CLASS}><ChevronDown class="size-3.5 shrink-0" strokeWidth={ICON_STROKE_WIDTH} /></span>
        </span>
      </div>
      <div class="-ml-4 overflow-hidden pt-2">
        <CollectionRow template={TABLE_TEMPLATE} gutter={NOTES_TABLE_ROW_GUTTER} header dividerTop>
          <div class="flex items-center justify-center self-stretch">{@render selectionBox()}</div>
          <div></div>
          <CollectionCell class="gap-1.5">
            <CollectionPropertyIcon kind="title" class="size-3.5 shrink-0 text-muted-foreground" />
            <span class="truncate">{t("vaultSetup.notes.name")}</span>
          </CollectionCell>
          <CollectionCell class="gap-1.5">
            <CollectionPropertyIcon kind="select" class="size-3.5 shrink-0 text-muted-foreground" />
            <span class="truncate">{t("vaultSetup.notes.role")}</span>
          </CollectionCell>
          <div class="grid min-h-(--collection-table-row-height) min-w-0 items-center justify-items-start self-stretch text-muted-foreground">
            <span class="grid size-9 place-items-center"><Plus size={14} strokeWidth={ICON_STROKE_WIDTH} class="size-3.5" /></span>
          </div>
        </CollectionRow>
        {#each NOTES_CAST as row (row.key)}
          <CollectionRow template={TABLE_TEMPLATE} gutter={NOTES_TABLE_ROW_GUTTER}>
            <div class="flex h-full items-center justify-center">{@render selectionBox()}</div>
            <div class="flex items-center justify-center self-stretch">
              <span class="flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground"><ChevronRight class="size-3.5" strokeWidth={ICON_STROKE_WIDTH} /></span>
            </div>
            <CollectionCell>
              <span class="flex h-8 w-full min-w-0 items-center rounded-sm border border-transparent px-1"><span class="truncate">{t(`vaultSetup.notes.characters.${row.key}`)}</span></span>
              <span class="ml-1 flex h-6 shrink-0 items-center rounded-md border border-border bg-popover px-1.5 text-[0.75rem] text-popover-foreground">{t("collections.property.open")}</span>
            </CollectionCell>
            <CollectionCell>
              {#if row.role}
                <span class="flex h-7 w-full min-w-0 items-center gap-2 rounded-md px-1.5">
                  <span class="flex min-w-0 flex-1 items-center gap-1.5">
                    <span class="size-2 shrink-0 rounded-full" style={`${notesBlockColorStyle(NOTES_ROLE_COLORS[row.role])}; background-color: var(--notes-block-color);`}></span>
                    <span class="truncate">{t(`vaultSetup.notes.roles.${row.role}`)}</span>
                  </span>
                  <ChevronDown size={13} strokeWidth={2} class="shrink-0 text-muted-foreground" />
                </span>
              {/if}
            </CollectionCell>
            <div></div>
          </CollectionRow>
        {/each}
        <!-- The table's New page row, as its quick add draws it closed. -->
        <CollectionRow template={TABLE_TEMPLATE} gutter={NOTES_TABLE_ROW_GUTTER}>
          <span class="col-span-full grid min-h-(--collection-table-row-height) grid-cols-subgrid items-center text-left text-collection text-muted-foreground">
            <span class="flex min-w-0 items-center gap-2 px-2" style:grid-column="3 / -1">
              <Plus class="size-4 shrink-0" />
              <span class="truncate">{t("notes.databaseNewPage")}</span>
            </span>
          </span>
        </CollectionRow>
      </div>
    </div>
  </div>
</div>
