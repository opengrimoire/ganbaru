<script lang="ts">
  import Book from "@lucide/svelte/icons/book";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Columns3 from "@lucide/svelte/icons/columns-3";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import Share2 from "@lucide/svelte/icons/share-2";
  import Star from "@lucide/svelte/icons/star";
  import Table2 from "@lucide/svelte/icons/table-2";
  import CollectionCell from "$lib/components/collections/CollectionCell.svelte";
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

  const HEADER_H = 56;
  const ICON_SIZE = 16;
  const ICON_STROKE_WIDTH = 1.75;
  const BUTTON_CLASS = "mobile-chrome-button flex w-(--mobile-chrome-column) shrink-0 items-center justify-center text-foreground";
  const TABLE_TEMPLATE = notesTableRowTemplate([NOTES_DATABASE_TITLE_COLUMN_WIDTH, NOTES_DATABASE_DEFAULT_COLUMN_WIDTH]);

  const BLOCKS: readonly { type: NotesBlockType; text: "quote" | "threads" | "bullet" }[] = [
    { type: "paragraph", text: "quote" },
    { type: "heading_2", text: "threads" },
    { type: "bulleted_list_item", text: "bullet" },
  ];
</script>

<div class="flex min-h-0 flex-1 flex-col overflow-hidden bg-(--cal-bg)">
  <div class="flex shrink-0 items-center px-(--mobile-chrome-inset)" style:height={`${HEADER_H}px`}>
    <div class="flex h-12 min-w-0 flex-1 items-center gap-1">
      <span class={BUTTON_CLASS}><PanelLeft size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
      <span class={BUTTON_CLASS}><Book size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
    </div>
    <span class={BUTTON_CLASS}><Share2 size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
    <span class={BUTTON_CLASS}><Star size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
    <span class={BUTTON_CLASS}><Ellipsis size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
  </div>

  <div class="flex flex-col px-4 pt-3">
    <div class="notes-editor-page-title pb-5 font-bold leading-[1.2] break-words">{t("vaultSetup.notes.page")}</div>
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
      <div class="flex min-h-10 items-center px-1 text-[1.4rem] leading-tight font-semibold">{t("vaultSetup.notes.database")}</div>
      <div class="flex items-center gap-1 py-1 text-[0.866667rem] font-medium">
        <span class="inline-flex h-8 items-center gap-1.5 rounded-md bg-accent px-2"><Table2 class="size-4" strokeWidth={ICON_STROKE_WIDTH} />{t("notes.databaseViewTable")}</span>
        <span class="inline-flex h-8 items-center gap-1.5 px-2 text-muted-foreground"><Columns3 class="size-4" strokeWidth={ICON_STROKE_WIDTH} />{t("notes.databaseViewBoard")}</span>
      </div>
      <div class="-ml-4 overflow-hidden pt-2">
        <CollectionRow template={TABLE_TEMPLATE} gutter={NOTES_TABLE_ROW_GUTTER} header dividerTop>
          <div></div>
          <div></div>
          <CollectionCell><span class="truncate">{t("vaultSetup.notes.name")}</span></CollectionCell>
          <CollectionCell><span class="truncate">{t("vaultSetup.notes.role")}</span></CollectionCell>
          <div></div>
        </CollectionRow>
        {#each NOTES_CAST as row (row.key)}
          <CollectionRow template={TABLE_TEMPLATE} gutter={NOTES_TABLE_ROW_GUTTER}>
            <div class="flex h-full items-center justify-center"><span class="size-4 rounded-sm border border-foreground/25"></span></div>
            <div></div>
            <CollectionCell><span class="truncate px-1">{t(`vaultSetup.notes.characters.${row.key}`)}</span></CollectionCell>
            <CollectionCell>
              {#if row.role}
                <span class="flex w-full min-w-0 items-center gap-1.5 px-1.5">
                  <span class="size-2 shrink-0 rounded-full" style={`${notesBlockColorStyle(NOTES_ROLE_COLORS[row.role])}; background-color: var(--notes-block-color);`}></span>
                  <span class="min-w-0 flex-1 truncate">{t(`vaultSetup.notes.roles.${row.role}`)}</span>
                  <ChevronDown size={13} strokeWidth={2} class="shrink-0 text-muted-foreground" />
                </span>
              {/if}
            </CollectionCell>
            <div></div>
          </CollectionRow>
        {/each}
      </div>
    </div>
  </div>
</div>
