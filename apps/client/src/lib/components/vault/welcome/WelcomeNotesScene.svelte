<script lang="ts" module>
  import { WELCOME_MIN_CANVAS_W } from "$lib/vault/welcome-canvas";

  /** Canvas geometry in logical pixels: a width and a height the room chooses between these bounds. */
  const MIN_CANVAS_W = WELCOME_MIN_CANVAS_W;
  const MAX_CANVAS_W = 920;
  const MIN_CANVAS_H = 470;
  const MAX_CANVAS_H = 650;
  /** The bezel around the canvas, matching the other welcome scenes (`p-1.5`). */
  const BEZEL = 6;

  export const NOTES_SCENE_MIN_WIDTH = MIN_CANVAS_W + 2 * BEZEL;
  export const NOTES_SCENE_MAX_WIDTH = MAX_CANVAS_W + 2 * BEZEL;
  export const NOTES_SCENE_MIN_HEIGHT = MIN_CANVAS_H + 2 * BEZEL;
  export const NOTES_SCENE_MAX_HEIGHT = MAX_CANVAS_H + 2 * BEZEL;
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import ArrowUpDown from "@lucide/svelte/icons/arrow-up-down";
  import Book from "@lucide/svelte/icons/book";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronsDownUp from "@lucide/svelte/icons/chevrons-down-up";
  import ChevronsUpDown from "@lucide/svelte/icons/chevrons-up-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ClipboardPaste from "@lucide/svelte/icons/clipboard-paste";
  import Columns3 from "@lucide/svelte/icons/columns-3";
  import Copy from "@lucide/svelte/icons/copy";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import Eye from "@lucide/svelte/icons/eye";
  import FileQuestionMark from "@lucide/svelte/icons/file-question-mark";
  import FileText from "@lucide/svelte/icons/file-text";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import ImagePlus from "@lucide/svelte/icons/image-plus";
  import LinkIcon from "@lucide/svelte/icons/link";
  import List from "@lucide/svelte/icons/list";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import Mic from "@lucide/svelte/icons/mic";
  import Palette from "@lucide/svelte/icons/palette";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import PanelRight from "@lucide/svelte/icons/panel-right";
  import PencilLine from "@lucide/svelte/icons/pencil-line";
  import Pilcrow from "@lucide/svelte/icons/pilcrow";
  import Plus from "@lucide/svelte/icons/plus";
  import Scissors from "@lucide/svelte/icons/scissors";
  import Search from "@lucide/svelte/icons/search";
  import Settings from "@lucide/svelte/icons/settings";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import Share2 from "@lucide/svelte/icons/share-2";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import SmilePlus from "@lucide/svelte/icons/smile-plus";
  import SquarePen from "@lucide/svelte/icons/square-pen";
  import Star from "@lucide/svelte/icons/star";
  import Table2 from "@lucide/svelte/icons/table-2";
  import CollectionCell from "$lib/components/collections/CollectionCell.svelte";
  import CollectionPropertyIcon from "$lib/components/collections/CollectionPropertyIcon.svelte";
  import CollectionRow from "$lib/components/collections/CollectionRow.svelte";
  import NotesCalloutEmbeddedRow from "$lib/components/notes/blocks/NotesCalloutEmbeddedRow.svelte";
  import {
    notesSlashCommandHint,
    notesSlashCommandIcon,
    notesSlashCommandLabel,
    notesSlashMenuCatalog,
    notesSlashMenuGroups,
  } from "$lib/components/notes/blocks/slash-menu-presentation";
  import { NOTES_TABLE_ROW_GUTTER, notesTableRowTemplate } from "$lib/components/notes/database/table-layout";
  import NotesPageIcon from "$lib/components/notes/pages/NotesPageIcon.svelte";
  import { NOTES_TEXT_CONTEXT_PARAGRAPH_ITEMS } from "$lib/components/notes/rich-text/text-context-menu-items";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { COMPACT_IDENTITY_AVATAR_SIZE } from "$lib/icon-sizing";
  import { WELCOME_PLACE_COLORS } from "$lib/vault/welcome-places";
  import WorkspaceBreadcrumbTerminalIcon from "$lib/components/ui/WorkspaceBreadcrumbTerminalIcon.svelte";
  import WelcomeCaret from "$lib/components/vault/welcome/WelcomeCaret.svelte";
  import WelcomeCursor from "$lib/components/vault/welcome/WelcomeCursor.svelte";
  import WelcomeExplorer, { welcomeExplorerWidth, type WelcomeExplorerItem } from "$lib/components/vault/welcome/WelcomeExplorer.svelte";
  import WelcomePhoneBottomBar from "$lib/components/vault/welcome/WelcomePhoneBottomBar.svelte";
  import WelcomePhoneDrawers from "$lib/components/vault/welcome/WelcomePhoneDrawers.svelte";
  import WelcomePhoneTopBar from "$lib/components/vault/welcome/WelcomePhoneTopBar.svelte";
  import WelcomeProjectViewCrumb from "$lib/components/vault/welcome/WelcomeProjectViewCrumb.svelte";
  import WelcomeTitleBar, { WELCOME_TITLE_BAR_PX, type WelcomeTitleTab } from "$lib/components/vault/welcome/WelcomeTitleBar.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { NotesCalloutLayer } from "$lib/notes/block-types/callout-layout";
  import { notesBlockColorStyle, notesBlockColorSwatchStyle } from "$lib/notes/blocks/color";
  import { notesBlockMarker, notesRichTextPreviewClass } from "$lib/notes/blocks/editor-ui";
  import { createCalloutPayload, DEFAULT_COLOR } from "$lib/notes/blocks/payloads";
  import { NOTES_DATABASE_DEFAULT_COLUMN_WIDTH, NOTES_DATABASE_TITLE_COLUMN_WIDTH } from "$lib/notes/database/table";
  import {
    NOTES_HIERARCHY_PANEL_LIST_PADDING,
    NOTES_HIERARCHY_PANEL_ROW_HEIGHT,
    notesHierarchyPanelChromeHeight,
  } from "$lib/notes/navigation/hierarchy-menu";
  import { sectionNotesSlashCommandItems } from "$lib/notes/editor/slash-commands";
  import {
    NOTES_TEXT_CONTEXT_SUBMENU_WIDTH,
    notesTextContextMenuPosition,
    notesTextContextSubmenuPosition,
  } from "$lib/notes/editor/text-context-menu";
  import type { NotesBlockType } from "$lib/notes/types";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { projectPickerPanelFrameStyle, projectPickerSubpanelGeometry } from "$lib/projects/picker-panels";
  import { projectNavigatorPanelGeometry } from "$lib/projects/toolbar";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { cn } from "$lib/utils";
  import { anchoredPanelStyle } from "$lib/utils/anchored-panel";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { pickSelectPopoverGeometry } from "$lib/utils/select-popover-position";
  import { compareSidebarNames } from "$lib/utils/sidebar-order";
  import { welcomeCursorFrame, welcomeSwipeReach, welcomeSwipeRoom, type WelcomeCursorPoint } from "$lib/vault/welcome-cursor";
  import { WELCOME_NO_HOVER, welcomeHoverAt, welcomeHoverSame } from "$lib/vault/welcome-hover";
  import {
    NOTES_CAST,
    NOTES_CURSOR,
    NOTES_BOARD_TRACK_TARGET,
    NOTES_PAGE_CONTENT_TARGET,
    NOTES_SLASH_CALLOUT_TARGET,
    NOTES_SUBMENU_LIST_TARGET,
    NOTES_SUBMENU_TARGET,
    NOTES_TOUCH,
    NOTES_HEADING_TYPE,
    NOTES_NAVIGATOR_FOLDER,
    NOTES_NAVIGATOR_FOLDER_ITEMS,
    NOTES_NAVIGATOR_ROOT,
    NOTES_NEW_CHARACTER,
    NOTES_NEW_ROLE,
    NOTES_ROLE_COLORS,
    NOTES_ROLE_ORDER,
    notesBoardActive,
    notesBoardScroll,
    notesBoardShown,
    notesCalloutAdded,
    notesContextMenuOpen,
    notesContextParagraphHighlighted,
    notesContextQuoteHighlighted,
    notesContextSubmenuOpen,
    notesHeadingAdded,
    notesHeadingCaretOn,
    notesHeadingText,
    notesLineCaretOn,
    notesLineText,
    notesNameCaretOn,
    notesNameDraft,
    notesNameFocused,
    notesNavigatorFolderOpen,
    notesNavigatorOpen,
    notesNewRole,
    notesOptionHovered,
    notesPageScroll,
    notesParagraphCaretOn,
    notesParagraphShown,
    notesParagraphText,
    notesQuoteLineType,
    notesQuoteParts,
    notesQuoteWordSelected,
    notesRoleHighlighted,
    notesRoleMenuOpen,
    notesRowAdded,
    notesSlashLineShown,
    notesSlashMenuOpen,
    notesSlashQuery,
    NOTES_EXPLORER_FOLDER_TARGET,
    notesExplorerExpanded,
    notesSidebarFolderOpen,
    notesSidebarShown,
    notesTouches,
    NOTES_SWIPE_ANCHORS,
    NOTES_TIMELINE,
    notesTimeline,
    notesSubmenuScroll,
    type NotesSceneCharacter,
    type NotesSceneNavigatorItem,
    type NotesSceneRole,
    type NotesSceneRow,
    type NotesScrollKey,
  } from "$lib/vault/welcome-notes-scene";
  import {
    welcomeSwipePlay,
    welcomeTimelineBase,
    welcomeTimelineScript,
    type WelcomeScrollPlay,
    type WelcomeTimeline,
  } from "$lib/vault/welcome-timeline";

  /**
   * One frame of the welcome scene on Notes, drawn with the app's own surfaces: on the Novel project's Characters page,
   * the Markdown shortcut for a heading turns an empty line into one, a paragraph is typed below it, a slash on the next
   * line opens the slash menu, which narrows to Callout as a query is typed, and the accepted callout is filled in. The
   * page then scrolls to its Cast database, where a row is added to the table, named, and given a role from its cell, and
   * the database switches to its Board view, which scrolls sideways to the new row's column. Back at the page's top, the
   * text context menu opens on its first line, and Quote under Paragraph turns the line into a quote. Last, the page's
   * place in the header opens the note navigator on the project's notes and folders, and the Worldbuilding folder shows
   * what it holds. Every style is a function of `elapsed`, with no CSS transitions. `timeline` is how this layout plays
   * the scene: a phone's finger swipes each scroll with as many drags as keep it inside what it scrolls.
   */
  let {
    elapsed: realElapsed,
    width,
    height,
    timeline = $bindable(NOTES_TIMELINE),
  }: { elapsed: number; width: number; height: number; timeline?: WelcomeTimeline<NotesScrollKey> } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";

  /**
   * How this layout plays the scene. A phone's finger swipes the page, the board, and the submenu as far as each needs
   * to go, in drags that keep it inside what it scrolls; the desktop wheel keeps the beats.
   */
  const played = $derived.by(() => {
    if (!mobileShell) return NOTES_TIMELINE;
    const plays: Partial<Record<NotesScrollKey, WelcomeScrollPlay>> = {};
    if (pageLayout) {
      const extent = pageLayout.viewport;
      plays.pageDown = welcomeSwipePlay(pageTargetPx, { extent, anchor: NOTES_SWIPE_ANCHORS.pageDown[1], forward: true });
      plays.pageBack = welcomeSwipePlay(pageTargetPx, { extent, anchor: NOTES_SWIPE_ANCHORS.pageBack[1], forward: false });
    }
    if (boardLayout) {
      plays.board = welcomeSwipePlay(boardTargetPx, { extent: boardLayout.viewport, anchor: NOTES_SWIPE_ANCHORS.board[0], forward: true });
    }
    if (submenuLayout) {
      plays.submenu = welcomeSwipePlay(submenuTargetPx, { extent: submenuLayout.viewport, anchor: NOTES_SWIPE_ANCHORS.submenu[1], forward: true });
    }
    return notesTimeline(plays);
  });
  /** The moment of the scene's beats this layout plays at the real `elapsed`. */
  const elapsed = $derived(welcomeTimelineBase(played, realElapsed));
  const cursorScript = $derived(welcomeTimelineScript(played, mobileShell ? NOTES_TOUCH : NOTES_CURSOR));

  $effect(() => {
    timeline = played;
  });

  /** The title bar on desktop, or the phone's top bar, tall enough for its context switcher. */
  const TOP_BAR_H = mobileShell ? 48 : WELCOME_TITLE_BAR_PX;
  /** The page header, as `--toolbar-h` sizes it. */
  const HEADER_H = 40;
  /** The title bar's end padding, as the title bar draws it. */
  const TITLE_BAR_END_PX = 6;
  const pageName = $derived(t("vaultSetup.notes.page"));
  /** The title bar's tabs: the Calendar, and the Novel project's page, which is showing. */
  const titleTabs = $derived<readonly WelcomeTitleTab[]>([{ place: null, active: false }, { place: pageName, active: true }]);
  /** The header's icons, as the breadcrumb and the page actions draw them. */
  const IDENTITY_ICON_SIZE = 14;
  const IDENTITY_ICON_STROKE_WIDTH = 1.5;
  const TOOL_ICON_STROKE_WIDTH = 1.75;
  const MOBILE_ICON_SIZE = 16;
  /** A phone header icon button, as the page header draws it. */
  const MOBILE_CHROME_BUTTON_CLASS = "mobile-chrome-button flex w-(--mobile-chrome-column) shrink-0 items-center justify-center text-foreground";
  /** A page action in the desktop header. */
  const PAGE_ACTION_CLASS = "flex h-7 min-w-7 shrink-0 items-center justify-center rounded-md px-1.5 text-foreground";
  const PAGE_ACTION_ICON_STROKE_WIDTH = 1.5;
  /** The window width from which the desktop header also shows when the page was last edited. */
  const EDITED_LABEL_MIN_W = 560;
  /** The actions of a page without an icon, a cover, or comments, above its title. */
  const TITLE_ACTIONS = [
    { Icon: SmilePlus, label: "notes.addPageIcon" },
    { Icon: ImagePlus, label: "notes.addPageCover" },
    { Icon: MessageSquare, label: "notes.addComment" },
  ] as const;
  /** The icon-only trigger of a collection's actions menu, which grows for a finger on a phone. */
  const ACTIONS_TRIGGER_CLASS = cn(
    "inline-flex h-8 shrink-0 items-center rounded px-2 text-muted-foreground",
    mobileShell && "min-h-(--panel-row-height) min-w-11",
  );

  /**
   * The explorer's toolbar, in the sidebar's order. Its toggle offers to collapse the folders once one is open. A phone
   * has no button to find the current file, and its search field is always open above the toolbar.
   */
  const explorerTools = $derived([
    SquarePen,
    FolderPlus,
    ArrowUpDown,
    ...(mobileShell ? [] : [FileQuestionMark]),
    notesSidebarFolderOpen(elapsed, mobileShell) ? ChevronsDownUp : ChevronsUpDown,
    ...(mobileShell ? [] : [Search]),
  ]);

  /** The editor's side padding, as the page pads itself on wide and narrow panes. */
  const EDITOR_WIDE_W = 640;
  const EDITOR_PAD_WIDE = 32;
  const EDITOR_PAD_NARROW = 16;
  /**
   * The table's tracks at the widths a new database gives Name and Role, as the table sizes them: a narrow page clips
   * what does not fit, as the table scrolls it sideways.
   */
  const TABLE_GUTTER = NOTES_TABLE_ROW_GUTTER;
  const TABLE_TEMPLATE = notesTableRowTemplate([NOTES_DATABASE_TITLE_COLUMN_WIDTH, NOTES_DATABASE_DEFAULT_COLUMN_WIDTH]);
  /** How far the table hangs into the page margin, at most the gutter's width, as the table does. */
  const TABLE_HANG_MAX_PX = 56;
  /** Room kept below the database once the page scrolls to it, and above its title at most. */
  const SCROLL_PAD_PX = 16;
  /** Room kept below Quote once the Paragraph submenu scrolls to it. */
  const SUBMENU_SCROLL_PAD_PX = 8;
  /** The slash menu's preferred height, in rem, as the editor caps it. */
  const SLASH_MAX_HEIGHT_REM = 22;
  /** A zero-width character that gives the slash line's anchor the height of a line of text. */
  const ZERO_WIDTH_SPACE = "​";
  /** The callout the slash line turns into, with the color and icon a new callout starts with. */
  const CALLOUT = createCalloutPayload("");
  const CALLOUT_LAYERS: readonly NotesCalloutLayer[] = [{ id: "callout", color: CALLOUT.color ?? DEFAULT_COLOR, first: true, last: true }];
  /** The note navigator's icons and its gap from the row a folder opens beside, as the hierarchy picker draws them. */
  const NAV_ICON_SIZE = mobileShell ? 18 : 13;
  const NAV_ICON_STROKE_WIDTH = 1.6;
  const NAV_PANEL_GAP_PX = 4;
  /** How far the folder's panel keeps from the window's edges, as the hierarchy picker keeps it. */
  const NAV_EDGE_MARGIN_PX = 8;
  /** The folder the navigator opens, as a cascading panel's chrome is estimated for it. */
  const NAV_FOLDER_PARENT = { kind: "folder", id: NOTES_NAVIGATOR_FOLDER } as const;

  /** A block the page starts with below its first line: its type and the key of its text. */
  interface NotesSceneBlock {
    type: NotesBlockType;
    text: "threads" | "bullet";
  }

  /** The blocks the page starts with between its first line and the empty line the scene writes into. */
  const PAGE_BLOCKS: readonly NotesSceneBlock[] = [
    { type: "heading_2", text: "threads" },
    { type: "bulleted_list_item", text: "bullet" },
  ];

  const canvasW = $derived(width - 2 * BEZEL);
  const canvasH = $derived(height - 2 * BEZEL);
  /** How far the desktop explorer beside the page has opened from its rail. */
  const explorerExpanded = $derived(notesExplorerExpanded(elapsed));
  const pageW = $derived(mobileShell ? canvasW : canvasW - welcomeExplorerWidth(canvasW, explorerExpanded));
  const editorPad = $derived(pageW >= EDITOR_WIDE_W ? EDITOR_PAD_WIDE : EDITOR_PAD_NARROW);
  const tableHang = $derived(Math.min(editorPad, TABLE_HANG_MAX_PX));

  const slashQuery = $derived(t("vaultSetup.notes.slashQuery"));
  const headingAdded = $derived(notesHeadingAdded(elapsed));
  const headingText = $derived(notesHeadingText(elapsed, t("vaultSetup.notes.heading")));
  const headingCaretOn = $derived(notesHeadingCaretOn(elapsed));
  const paragraphShown = $derived(notesParagraphShown(elapsed));
  const paragraphText = $derived(notesParagraphText(elapsed, t("vaultSetup.notes.paragraph")));
  const paragraphCaretOn = $derived(notesParagraphCaretOn(elapsed));
  const slashLineShown = $derived(notesSlashLineShown(elapsed));
  const lineText = $derived(notesLineText(elapsed, slashQuery, t("vaultSetup.notes.callout")));
  const lineCaretOn = $derived(notesLineCaretOn(elapsed));
  const calloutAdded = $derived(notesCalloutAdded(elapsed));
  const slashOpen = $derived(notesSlashMenuOpen(elapsed));
  const typedQuery = $derived(notesSlashQuery(elapsed, slashQuery));
  /** The slash menu's groups for the query typed so far, as a fresh vault lists them with no recent blocks yet. */
  const slashGroups = $derived(
    notesSlashMenuGroups(sectionNotesSlashCommandItems(notesSlashMenuCatalog(true, t), typedQuery, []), t).filter((group) => group.items.length > 0),
  );
  /** The menu highlights its first item, as it does while nothing else is under the pointer. */
  const slashActiveKey = $derived(slashGroups[0]?.items[0]?.key);

  const scroll = $derived(notesPageScroll(realElapsed, mobileShell, played));
  const rowAdded = $derived(notesRowAdded(elapsed));
  const nameFocused = $derived(notesNameFocused(elapsed));
  const newName = $derived(t(`vaultSetup.notes.characters.${NOTES_NEW_CHARACTER}`));
  const nameDraft = $derived(notesNameDraft(elapsed, newName));
  const caretOn = $derived(notesNameCaretOn(elapsed));
  const menuOpen = $derived(notesRoleMenuOpen(elapsed));
  const newRole = $derived(notesNewRole(elapsed));
  const boardActive = $derived(notesBoardActive(elapsed));
  const boardShown = $derived(notesBoardShown(elapsed));
  const boardScroll = $derived(notesBoardScroll(realElapsed, mobileShell, played));
  const quoteParts = $derived(notesQuoteParts(t("vaultSetup.notes.quote"), t("vaultSetup.notes.quoteWord")));
  const quoteLineType = $derived(notesQuoteLineType(elapsed));
  const contextOpen = $derived(notesContextMenuOpen(elapsed));
  const submenuOpen = $derived(notesContextSubmenuOpen(elapsed));
  const submenuScroll = $derived(notesSubmenuScroll(realElapsed, mobileShell, played));
  /** A long press selects the word it lands on, so a phone's menu offers what applies to a selection. */
  const contextHasSelection = mobileShell;
  const quoteWordSelected = $derived(mobileShell && notesQuoteWordSelected(elapsed));
  const navigatorOpen = $derived(notesNavigatorOpen(elapsed));
  const navigatorFolderOpen = $derived(notesNavigatorFolderOpen(elapsed));
  /** The project's notes and folders and the opened folder's, as the navigator orders them: folders first, then by name. */
  const navigatorRoot = $derived(navigatorOrder(NOTES_NAVIGATOR_ROOT));
  const navigatorFolder = $derived(navigatorOrder(NOTES_NAVIGATOR_FOLDER_ITEMS));
  /** The sidebar's rows: the project's notes and folders, with what the Worldbuilding folder holds under it once it unfolds. */
  const explorerItems = $derived(
    navigatorRoot.flatMap((item): WelcomeExplorerItem[] => {
      const folder = item.key === NOTES_NAVIGATOR_FOLDER;
      const open = folder && notesSidebarFolderOpen(elapsed, mobileShell);
      const row = explorerItem(item, 0, open);
      if (!folder) return [row];
      const pressed = mobileShell && notesTouches(elapsed).folder > 0;
      return [{ ...row, pressed, cursor: NOTES_EXPLORER_FOLDER_TARGET }, ...(open ? navigatorFolder.map((child) => explorerItem(child, 1, false)) : [])];
    }),
  );

  /** The database's rows: the cast it starts with, then the added row with the role it has so far. */
  const rows = $derived<readonly NotesSceneRow[]>(rowAdded ? [...NOTES_CAST, { key: NOTES_NEW_CHARACTER, role: newRole }] : NOTES_CAST);
  /** Each role's cards on the board, in row order, and the column of rows without a role, which the board also shows empty. */
  const columns = $derived([...NOTES_ROLE_ORDER, null].map((role) => ({ role, cards: rows.filter((row) => row.role === role) })));

  /** Whether the desktop pointer has left the canvas, where it hovers the named parts under it. A phone's touch hovers nothing. */
  const cursorAway = $derived(welcomeCursorFrame(cursorScript, realElapsed).away);
  let cursorPoint = $state<WelcomeCursorPoint | null>(null);
  let hover = $state<readonly string[]>(WELCOME_NO_HOVER);

  let canvas = $state<HTMLDivElement>();
  let pageViewport = $state<HTMLDivElement>();
  let pageContent = $state<HTMLDivElement>();
  let database = $state<HTMLDivElement>();
  let roleCell = $state<HTMLDivElement>();
  let roleMenu = $state<HTMLDivElement>();
  let slashAnchor = $state<HTMLSpanElement>();
  let slashMenu = $state<HTMLDivElement>();
  let slashScroll = $state<HTMLDivElement>();
  let boardViewport = $state<HTMLDivElement>();
  let boardTrack = $state<HTMLDivElement>();
  let boardColumns = $state<Partial<Record<NotesSceneRole | "empty", HTMLDivElement>>>({});
  let quoteWord = $state<HTMLSpanElement>();
  let contextMenu = $state<HTMLDivElement>();
  let contextParagraph = $state<HTMLSpanElement>();
  let contextSubmenu = $state<HTMLDivElement>();
  let contextSubmenuBody = $state<HTMLDivElement>();
  let notesArea = $state<HTMLDivElement>();
  let breadcrumb = $state<HTMLSpanElement>();
  let navPanel = $state<HTMLDivElement>();
  let navChild = $state<HTMLDivElement>();

  /** A box in the logical pixels of the element it is measured against. */
  interface Box {
    top: number;
    left: number;
    width: number;
    height: number;
  }

  /** Bumped whenever the canvas or the page resizes, or fonts finish loading, so the layout is measured again. */
  let layoutTick = $state(0);
  /** The page's scroll range down to the database, measured unscrolled. */
  let pageLayout = $state<{ viewport: number; content: number; top: number; bottom: number } | null>(null);
  /** The role cell on the canvas and the role menu's size, measured as the menu opens. */
  let menuLayout = $state<{ cell: Box; width: number; height: number } | null>(null);
  /**
   * The slash line's start on the canvas, the slash menu's chrome and list heights, and the root font size its height cap
   * is in, measured as its contents change.
   */
  let slashLayout = $state<{ trigger: Box; chrome: number; list: number; rem: number } | null>(null);
  /** The board's visible width, the width of all its columns, and the new row's column within them, measured unscrolled. */
  let boardLayout = $state<{ viewport: number; content: number; left: number; right: number } | null>(null);
  /**
   * The word the context menu opens on, on the canvas with the page at its top, the menu's height, its Paragraph row
   * within it, and the submenu's size, measured as the menu opens.
   */
  let contextLayout = $state<{ word: Box; height: number; paragraph: Box; submenu: { width: number; height: number } } | null>(null);
  /** The submenu's visible height, the height of its whole list, and the Quote row's top and bottom within it, measured unscrolled. */
  let submenuLayout = $state<{ viewport: number; content: number; quoteTop: number; quoteBottom: number } | null>(null);
  /**
   * The page's place in the header and the Notes view on the canvas, the navigator's height and the folder's row within
   * it, and the folder panel's height, measured as the navigator opens.
   */
  let navLayout = $state<{ trigger: Box; bounds: Box; height: number; row: Box; childHeight: number } | null>(null);

  $effect(() => {
    const bump = () => {
      layoutTick += 1;
    };
    const observed = [canvas, pageContent].filter((element): element is HTMLDivElement => element !== undefined);
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(bump);
    for (const element of observed) observer?.observe(element);
    const fonts = typeof document === "undefined" ? undefined : document.fonts;
    fonts?.addEventListener("loadingdone", bump);
    return () => {
      observer?.disconnect();
      fonts?.removeEventListener("loadingdone", bump);
    };
  });

  /** Measure the page and its menus once they lay themselves out for the canvas, the language, and the typed query. */
  $effect(() => {
    void layoutTick;
    void canvasW;
    void canvasH;
    void localization.locale;
    void menuOpen;
    void typedQuery;
    void contextOpen;
    void navigatorOpen;
    if (pageViewport && pageContent && database) {
      const box = relBox(database, pageContent);
      pageLayout = { viewport: pageViewport.clientHeight, content: pageContent.offsetHeight, top: box.top, bottom: box.top + box.height };
    }
    if (canvas && roleCell && roleMenu) {
      menuLayout = { cell: relBox(roleCell, canvas), width: roleMenu.offsetWidth, height: roleMenu.offsetHeight };
    }
    const newColumn = boardColumns[NOTES_NEW_ROLE];
    if (boardViewport && boardTrack && newColumn) {
      boardLayout = {
        viewport: boardViewport.clientWidth,
        content: boardTrack.scrollWidth,
        left: newColumn.offsetLeft,
        right: newColumn.offsetLeft + newColumn.offsetWidth,
      };
    }
    if (canvas && slashAnchor && slashMenu && slashScroll) {
      slashLayout = {
        trigger: relBox(slashAnchor, canvas),
        chrome: slashMenu.offsetHeight - slashScroll.clientHeight,
        list: slashScroll.scrollHeight,
        rem: Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16,
      };
    }
    if (canvas && quoteWord && contextMenu && contextParagraph && contextSubmenu && untrack(() => scrollPx) === 0) {
      contextLayout = {
        word: relBox(quoteWord, canvas),
        height: contextMenu.offsetHeight,
        paragraph: relBox(contextParagraph, contextMenu),
        submenu: { width: contextSubmenu.offsetWidth, height: contextSubmenu.offsetHeight },
      };
    }
    const contextQuote = contextSubmenuBody?.querySelector<HTMLElement>('[data-cursor="notes-context-quote"]');
    if (contextSubmenuBody && contextQuote && untrack(() => submenuScrollPx) === 0) {
      const quote = relBox(contextQuote, contextSubmenuBody);
      submenuLayout = {
        viewport: contextSubmenuBody.clientHeight,
        content: contextSubmenuBody.scrollHeight,
        quoteTop: quote.top,
        quoteBottom: quote.top + quote.height,
      };
    }
    const folderRow = navPanel?.querySelector<HTMLElement>('[data-cursor~="notes-nav-folder"]');
    if (canvas && notesArea && breadcrumb && navPanel && navChild && folderRow) {
      navLayout = {
        trigger: relBox(breadcrumb, canvas),
        bounds: relBox(notesArea, canvas),
        height: navPanel.offsetHeight,
        row: relBox(folderRow, navPanel),
        childHeight: navChild.offsetHeight,
      };
    }
  });

  /**
   * The context menu's place at the middle of the word it opens on, as the editor places it at a right click or a long
   * press, and its submenu's place beside the Paragraph row, both kept in the canvas as the editor keeps them in the window.
   */
  const contextPlace = $derived.by(() => {
    if (!contextLayout) return null;
    const { word, height, paragraph, submenu } = contextLayout;
    const viewport = { width: canvasW, height: canvasH };
    const root = notesTextContextMenuPosition({ x: word.left + word.width / 2, y: word.top + word.height / 2 }, viewport, height);
    const anchor = {
      left: root.left + paragraph.left,
      right: root.left + paragraph.left + paragraph.width,
      top: root.top + paragraph.top,
      bottom: root.top + paragraph.top + paragraph.height,
    };
    return { root, submenu: notesTextContextSubmenuPosition(anchor, submenu, viewport) };
  });

  /**
   * The navigator's place below the page's place in the header, kept in the Notes view as the header keeps it, and the
   * folder panel's place beside the folder's row, kept in the Notes view and the canvas as the picker keeps it in the
   * window.
   */
  const navPlace = $derived.by(() => {
    if (!navLayout) return null;
    const { trigger, bounds, height, row, childHeight } = navLayout;
    const root = projectNavigatorPanelGeometry({
      anchorLeft: trigger.left,
      anchorBottom: trigger.top + trigger.height,
      viewportWidth: canvasW,
      viewportHeight: canvasH,
      boundsLeft: bounds.left,
      boundsRight: bounds.left + bounds.width,
      boundsTop: bounds.top,
      boundsBottom: bounds.top + bounds.height,
    });
    const rootHeight = Math.min(height, root.height);
    const rowTop = root.top + row.top;
    const rowLeft = root.left + row.left;
    const child = projectPickerSubpanelGeometry({
      anchorRect: { left: rowLeft, right: rowLeft + row.width, top: rowTop, bottom: rowTop + row.height, width: row.width, height: row.height },
      panelRect: { left: root.left, right: root.left + root.width, top: root.top, bottom: root.top + rootHeight, width: root.width, height: rootHeight },
      bounds: {
        left: Math.max(bounds.left, NAV_EDGE_MARGIN_PX),
        right: Math.min(bounds.left + bounds.width, canvasW - NAV_EDGE_MARGIN_PX),
        top: Math.max(bounds.top, NAV_EDGE_MARGIN_PX),
        bottom: Math.min(bounds.top + bounds.height, canvasH - NAV_EDGE_MARGIN_PX),
      },
      gap: NAV_PANEL_GAP_PX,
      footerHeight: notesHierarchyPanelChromeHeight(NAV_FOLDER_PARENT, false),
      panelHeight: childHeight || undefined,
      projectCount: Math.max(1, NOTES_NAVIGATOR_FOLDER_ITEMS.length),
      visibleRows: null,
      listPadding: NOTES_HIERARCHY_PANEL_LIST_PADDING,
      rowHeight: NOTES_HIERARCHY_PANEL_ROW_HEIGHT,
    });
    return { root, child: child.panel };
  });

  /** The navigator's style, sized by its rows up to the room below the header, and kept laid out while closed so its size is known. */
  const navPanelStyle = $derived.by(() => {
    if (!navPlace) return "visibility: hidden";
    const { left, top, width, height } = navPlace.root;
    const style = `left: ${Math.round(left)}px; top: ${Math.round(top)}px; width: ${Math.round(width)}px; max-height: ${height}px`;
    return navigatorOpen ? style : `${style}; visibility: hidden`;
  });

  /** The folder panel's style, sized by its rows as the picker sizes a cascading panel, and kept laid out while closed. */
  const navChildStyle = $derived.by(() => {
    if (!navPlace) return "visibility: hidden";
    const style = `${projectPickerPanelFrameStyle(navPlace.child)}; height: auto`;
    return navigatorFolderOpen ? style : `${style}; visibility: hidden`;
  });

  /** The slash menu's place beside the slash, as the editor places it, kept laid out while closed so its size is known. */
  const slashMenuStyle = $derived.by(() => {
    if (!slashLayout) return "visibility: hidden";
    const { trigger, chrome, list, rem } = slashLayout;
    const style = anchoredPanelStyle({
      triggerRect: { top: trigger.top, left: trigger.left, right: trigger.left + trigger.width, bottom: trigger.top + trigger.height },
      viewportWidth: canvasW,
      viewportHeight: canvasH,
      preferredWidth: FLOATING_WIDTH.lg,
      preferredMaxHeight: Math.min(SLASH_MAX_HEIGHT_REM * rem, list + chrome),
    });
    return slashOpen ? style : `${style}; visibility: hidden`;
  });

  /**
   * How far the page scrolls down: enough to keep the database in view below, but never past its top. A phone's finger
   * swipes on past the least scroll by its reach of the page's height, while the database's top stays in view and the
   * page's end stays at or below the viewport's. It stops at one stroke each way when that still shows the whole
   * database, without the room kept below it.
   */
  const pageTargetPx = $derived.by(() => {
    if (!pageLayout) return 0;
    const { viewport, content, top, bottom } = pageLayout;
    const high = Math.max(0, top - SCROLL_PAD_PX);
    const low = Math.min(high, Math.max(0, bottom + SCROLL_PAD_PX - viewport));
    if (!mobileShell) return low;
    const target = welcomeSwipeReach({ low, high: Math.max(low, Math.min(high, content - viewport)) }, 0, viewport);
    const stroke = Math.min(
      welcomeSwipeRoom({ extent: viewport, anchor: NOTES_SWIPE_ANCHORS.pageDown[1], forward: true }),
      welcomeSwipeRoom({ extent: viewport, anchor: NOTES_SWIPE_ANCHORS.pageBack[1], forward: false }),
    );
    return target > stroke && Math.min(high, Math.max(0, bottom - viewport)) <= stroke ? stroke : target;
  });
  const scrollPx = $derived(pageTargetPx * scroll);

  /**
   * How far the board scrolls sideways: enough to show the new row's column in full, or to its start on a phone, where a
   * swipe settles on a column, but never past the last column.
   */
  const boardTargetPx = $derived.by(() => {
    if (!boardLayout) return 0;
    const { viewport, content, left, right } = boardLayout;
    const target = mobileShell ? left : Math.max(0, right - viewport);
    return Math.min(target, Math.max(0, content - viewport));
  });
  const boardScrollPx = $derived(boardTargetPx * boardScroll);

  /**
   * How far the Paragraph submenu scrolls: enough to show Quote in full with the list's padding below it, and none when it
   * already shows. A phone's finger swipes on past that by its reach of the list's height, while Quote's top stays in view
   * and the list's end stays at or below the submenu's.
   */
  const submenuTargetPx = $derived.by(() => {
    if (!submenuLayout) return 0;
    const { viewport, content, quoteTop, quoteBottom } = submenuLayout;
    const end = Math.max(0, content - viewport);
    const low = Math.min(Math.max(0, quoteBottom + SUBMENU_SCROLL_PAD_PX - viewport), end);
    const high = Math.max(low, Math.min(quoteTop - SUBMENU_SCROLL_PAD_PX, end));
    return mobileShell ? welcomeSwipeReach({ low, high }, 0, viewport) : low;
  });
  const submenuScrollPx = $derived(submenuTargetPx * submenuScroll);

  /** The open role menu's place, below its cell when it fits there and above it otherwise. */
  const menuPlace = $derived.by(() => {
    if (!menuLayout || !menuOpen) return null;
    const { cell } = menuLayout;
    return pickSelectPopoverGeometry({
      triggerRect: { ...cell, right: cell.left + cell.width, bottom: cell.top + cell.height },
      boundaryRect: { top: 0, left: 0, right: canvasW, bottom: canvasH, width: canvasW, height: canvasH },
      contentHeight: menuLayout.height,
      contentWidth: menuLayout.width,
    });
  });

  /** Follow the desktop pointer across the page as it moves and as the page scrolls or changes under it. */
  $effect(() => {
    void elapsed;
    void scrollPx;
    void layoutTick;
    const next = mobileShell || cursorAway || !canvas ? WELCOME_NO_HOVER : welcomeHoverAt(canvas, canvasW, cursorPoint);
    if (!welcomeHoverSame(next, untrack(() => hover))) hover = next;
  });

  /** Whether the part named `name` is under the desktop pointer. */
  function hovered(name: string): boolean {
    return hover.includes(name);
  }

  /** Whether the table holds its hover feedback back, as it does while a cell menu is open or a cell's text field is focused. */
  const tableHoverHeld = $derived(menuOpen || nameFocused);

  /** A block's row in the page, tinted while it is under the desktop pointer. */
  function blockClass(name: string): string {
    return cn("flex min-w-0 items-start gap-1 rounded-md py-0.5 pr-2", hovered(`block:${name}`) && "bg-accent/50");
  }

  /** Whether a table row is under the desktop pointer. */
  function rowHovered(key: NotesSceneCharacter): boolean {
    return hovered(`row:${key}`);
  }

  /** The row highlight while the row is hovered and the table does not hold hover feedback back. */
  function rowStyle(key: NotesSceneCharacter): string | undefined {
    return !tableHoverHeld && rowHovered(key) ? "--collection-row-hover: var(--collection-row-highlight);" : undefined;
  }

  /**
   * The background of a table cell: highlighted under the pointer while the table does not hold hover feedback back, and
   * for the new row's title while it is focused and its role cell while its menu is open or from its touch on a phone.
   */
  function cellBackground(name: string, cell: "name" | "role" | null): string {
    const highlighted =
      (cell === "name" && nameFocused) ||
      (mobileShell ? cell === "role" && notesRoleHighlighted(elapsed) : (cell === "role" && menuOpen) || (!tableHoverHeld && hovered(name)));
    return `background-image: ${highlighted ? "linear-gradient(var(--collection-highlight), var(--collection-highlight))" : "none"}`;
  }

  /** A role's name, or the empty cell's label. */
  function roleName(role: NotesSceneRole | null): string {
    return role === null ? t("notes.databaseTableEmptyCell") : t(`vaultSetup.notes.roles.${role}`);
  }

  function characterName(key: NotesSceneCharacter): string {
    return t(`vaultSetup.notes.characters.${key}`);
  }

  /** A note's or folder's row in the sidebar, `depth` folders in. */
  function explorerItem(item: NotesSceneNavigatorItem, depth: number, open: boolean): WelcomeExplorerItem {
    const icon = item.kind === "page" ? FileText : open ? FolderOpen : Folder;
    return { key: item.key, label: navigatorName(item), icon, depth, disclosure: item.kind === "page" && item.hasChildren, selected: item.key === "page" };
  }

  /** A navigator row's name: the Characters page the scene is on, or one of the project's other notes and folders. */
  function navigatorName(item: NotesSceneNavigatorItem): string {
    return item.key === "page" ? pageName : t(`vaultSetup.notes.navigation.${item.key}`);
  }

  /** `items` in the navigator's order for a fresh project: folders before notes, then by name. */
  function navigatorOrder(items: readonly NotesSceneNavigatorItem[]): NotesSceneNavigatorItem[] {
    const rank = (item: NotesSceneNavigatorItem) => (item.kind === "folder" ? 0 : 1);
    return [...items].sort((left, right) => rank(left) - rank(right) || compareSidebarNames(navigatorName(left), navigatorName(right)));
  }

  /** Whether the Ally option shows as hovered: under the pointer on desktop, or just before its touch lands on a phone. */
  function optionHovered(role: NotesSceneRole | null): boolean {
    if (mobileShell) return role === NOTES_NEW_ROLE && notesOptionHovered(elapsed);
    return hovered(`option:${role ?? "empty"}`);
  }

  /**
   * An element's place within `ancestor`, in the ancestor's logical pixels, so the scene's scale and any transform the two
   * share do not count.
   */
  function relBox(element: HTMLElement, ancestor: HTMLElement): Box {
    const rect = element.getBoundingClientRect();
    const origin = ancestor.getBoundingClientRect();
    const scale = ancestor.offsetWidth > 0 && origin.width > 0 ? origin.width / ancestor.offsetWidth : 1;
    return {
      top: (rect.top - origin.top) / scale,
      left: (rect.left - origin.left) / scale,
      width: rect.width / scale,
      height: rect.height / scale,
    };
  }
</script>

<!-- A select option's colored dot, as the database draws it. -->
{#snippet dot(role: NotesSceneRole)}
  <span class="size-2 shrink-0 rounded-full" style={`${notesBlockColorStyle(NOTES_ROLE_COLORS[role])}; background-color: var(--notes-block-color);`}></span>
{/snippet}

<!-- A role, or no role, as the board's column headers draw it. -->
{#snippet badge(role: NotesSceneRole | null)}
  <span
    class="inline-flex max-w-full min-w-0 items-center gap-1.5 rounded-full px-2 py-0.5 text-[0.733333rem] font-medium"
    style={`${notesBlockColorStyle(role ? NOTES_ROLE_COLORS[role] : DEFAULT_COLOR)}; background-color: color-mix(in srgb, var(--notes-block-color) 15%, var(--card)); color: var(--foreground);`}
  >
    <span class="size-2 shrink-0 rounded-full bg-(--notes-block-color)"></span>
    <span class="truncate">{role ? roleName(role) : t("notes.databaseTablePresentation.noValue")}</span>
  </span>
{/snippet}

<!-- A table's selection box, as a fresh database draws it. -->
{#snippet selectionBox()}
  <span class={cn("shrink-0 rounded-sm border border-foreground/25", mobileShell ? "size-5" : "size-4")}></span>
{/snippet}

<!-- The trigger of a collection's actions menu. -->
{#snippet actionsTrigger()}
  <span class={ACTIONS_TRIGGER_CLASS}><Ellipsis class="size-3.5 shrink-0" strokeWidth={1.75} /></span>
{/snippet}

<!-- A context menu row the scene does not pick, dimmed while it does not apply and highlighted under the pointer while it does. -->
{#snippet contextRow(key: string, Icon: typeof Pilcrow, label: string, enabled: boolean, submenu = false)}
  <span data-scene-hover={`context:${key}`} class={cn("menu-item", !enabled && "text-muted-foreground/60")} data-highlighted={enabled && hovered(`context:${key}`) ? "" : undefined}>
    <Icon class="size-4 shrink-0" />
    <span class="flex-1">{label}</span>
    {#if submenu}<ChevronRight class="size-4 shrink-0" />{/if}
  </span>
{/snippet}

<!-- A navigator row's icon, as the hierarchy picker draws it. -->
{#snippet navigatorIcon(item: NotesSceneNavigatorItem)}
  {#if item.kind === "folder"}
    <Folder size={NAV_ICON_SIZE} strokeWidth={NAV_ICON_STROKE_WIDTH} class="shrink-0" />
  {:else}
    <FileText size={NAV_ICON_SIZE} strokeWidth={NAV_ICON_STROKE_WIDTH} class="shrink-0" />
  {/if}
{/snippet}

<!-- The desktop note navigator's contents, as the hierarchy picker draws them: the search field with its order and archived toggles, the rows, and the footer that adds a folder or a note. -->
{#snippet navigatorBody(items: readonly NotesSceneNavigatorItem[], search: boolean)}
  {#if search}
    <div class="shrink-0 px-1.5 pt-1.5">
      <div class="field flex items-center gap-1.5 py-0 pr-1">
        <Search size={NAV_ICON_SIZE} strokeWidth={NAV_ICON_STROKE_WIDTH} class="shrink-0 text-popover-foreground/60" />
        <span class="field-bare truncate text-muted-foreground">{t("notes.searchPlaceholder")}</span>
        <span class="flex shrink-0 items-center">
          {#each [ArrowUpDown, Eye] as Icon, index (index)}
            <span class="flex h-6 w-6 shrink-0 items-center justify-center rounded text-popover-foreground/60">
              <Icon size={NAV_ICON_SIZE} strokeWidth={NAV_ICON_STROKE_WIDTH} />
            </span>
          {/each}
        </span>
      </div>
    </div>
  {/if}
  <div class="relative flex min-h-0 flex-auto flex-col">
    <div class="hide-scrollbar surface-floating-body min-h-0 flex-auto overflow-y-auto">
      <div class="grid">
        {#each items as item (item.key)}
          <span
            data-cursor={item.key === NOTES_NAVIGATOR_FOLDER ? "notes-nav-folder" : undefined}
            data-scene-hover={`nav:${item.key}`}
            class="menu-item text-popover-foreground"
            data-highlighted={hovered(`nav:${item.key}`) ? "" : undefined}
          >
            {@render navigatorIcon(item)}
            <span class="min-w-0 flex-1 truncate">{navigatorName(item)}</span>
            {#if item.hasChildren}
              <ChevronRight size={NAV_ICON_SIZE} strokeWidth={NAV_ICON_STROKE_WIDTH} class="shrink-0 text-popover-foreground/45" />
            {/if}
          </span>
        {/each}
      </div>
    </div>
  </div>
  <div class="relative z-10 shrink-0 bg-popover p-1.5">
    <div class="pointer-events-none absolute top-0 right-1.5 left-1.5 border-t border-border/70"></div>
    <div class="flex min-h-8 items-center">
      {#each [{ Icon: FolderPlus, label: t("notes.newFolder") }, { Icon: SquarePen, label: t("notes.newPage") }] as action, index (index)}
        {#if index > 0}<div class="mx-1 h-5 border-l border-border/70"></div>{/if}
        <span class="flex min-h-8 min-w-0 flex-1 items-center justify-center gap-1.5 rounded-floating-item px-1 text-popover-foreground">
          <action.Icon size={NAV_ICON_SIZE} strokeWidth={NAV_ICON_STROKE_WIDTH} />
          <span class="truncate">{action.label}</span>
        </span>
      {/each}
    </div>
  </div>
{/snippet}

<!-- A board card, as the board draws it. -->
{#snippet card(row: NotesSceneRow)}
  {@const cardHovered = hovered(`card:${row.key}`)}
  <div class={cn("collection-card relative min-w-0 rounded-lg border bg-card text-card-foreground shadow-sm", cardHovered ? "border-foreground/25" : "border-border")} data-scene-hover={`card:${row.key}`}>
    <div class="p-3">
      <div class="flex min-w-0 items-start gap-1.5">
        {#if !mobileShell}
          <span
            data-scene-hover={`grip:${row.key}`}
            class={cn("mt-1 flex size-6 shrink-0 items-center justify-center rounded text-muted-foreground", hovered(`grip:${row.key}`) && "bg-accent")}
          >
            <GripVertical class="size-3.5" />
          </span>
        {/if}
        <span
          data-scene-hover={`card-title:${row.key}`}
          class={cn("flex min-h-8 min-w-0 flex-1 items-center rounded-sm text-left text-[0.866667rem] font-medium", hovered(`card-title:${row.key}`) && "text-primary")}
        >
          <span class="line-clamp-3">{characterName(row.key)}</span>
        </span>
        {@render actionsTrigger()}
      </div>
    </div>
  </div>
{/snippet}

<!-- The phone's sidebar, under the page until a swipe uncovers it. -->
{#snippet phoneSidebar()}
  <WelcomeExplorer items={explorerItems} searchLabel={t("notes.searchLabel")} tools={explorerTools} searchHeight={TOP_BAR_H} />
{/snippet}

<!-- The Notes view: the page's header, the page, and the menus it opens. -->
{#snippet notesPage()}
  <div bind:this={notesArea} class="relative flex min-h-0 min-w-0 flex-1 flex-col bg-(--cal-bg)">
    {#if mobileShell}
      <div class="flex shrink-0 items-center gap-0 px-(--mobile-chrome-inset)" style:height={`${HEADER_H}px`}>
        <div class="flex h-12 min-w-0 flex-1 items-center gap-0">
          <span class={MOBILE_CHROME_BUTTON_CLASS}><PanelLeft size={MOBILE_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
          <span class={MOBILE_CHROME_BUTTON_CLASS}><Book size={MOBILE_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
        </div>
        <!-- A phone does not start sharing a page, so its header has no share button. -->
        {#each [Mic, Star, Ellipsis] as Icon, index (index)}
          <span class={MOBILE_CHROME_BUTTON_CLASS}><Icon size={MOBILE_ICON_SIZE} strokeWidth={PAGE_ACTION_ICON_STROKE_WIDTH} /></span>
        {/each}
      </div>
    {:else}
      <div class="flex shrink-0 items-center gap-1 px-3" style:height={`${HEADER_H}px`}>
        <span class="flex h-7 min-w-0 items-center gap-0.5 overflow-hidden text-identity font-medium">
          <span class="flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5">
            <ProjectAvatar place={{ name: t("vaultSetup.film.personalGroup"), color: WELCOME_PLACE_COLORS.personal }} size={COMPACT_IDENTITY_AVATAR_SIZE} class="shrink-0" />
            <span class="truncate">{t("vaultSetup.film.personalGroup")}</span>
          </span>
          <span class="shrink-0 px-0.5 font-semibold text-muted-foreground">/</span>
          <span class="flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5">
            <ProjectAvatar place={{ name: t("vaultSetup.projects.project"), color: WELCOME_PLACE_COLORS.novel }} size={COMPACT_IDENTITY_AVATAR_SIZE} class="shrink-0" />
            <span class="truncate">{t("vaultSetup.projects.project")}</span>
          </span>
          <WelcomeProjectViewCrumb view="notes" />
          <span class="shrink-0 px-0.5 font-semibold text-muted-foreground">/</span>
          <span
            bind:this={breadcrumb}
            data-cursor="notes-breadcrumb"
            data-scene-hover="breadcrumb:page"
            class={cn("flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5", (navigatorOpen || hovered("breadcrumb:page")) && "bg-accent")}
          >
            <FileText size={IDENTITY_ICON_SIZE} strokeWidth={IDENTITY_ICON_STROKE_WIDTH} class="shrink-0" />
            <span class="truncate">{pageName}</span>
            <WorkspaceBreadcrumbTerminalIcon kind="chevron" class="shrink-0 text-muted-foreground" />
          </span>
          <span class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md"><WorkspaceBreadcrumbTerminalIcon kind="plus" /></span>
        </span>
        <span class="flex-1"></span>
        <span class="flex shrink-0 items-center gap-1">
          {#if canvasW >= EDITED_LABEL_MIN_W}
            <span class="flex h-7 max-w-40 items-center rounded-md px-2 text-[0.8rem] text-foreground">
              <span class="truncate">{t("notes.metadataEdited", t("notes.metadataJustNow"))}</span>
            </span>
          {/if}
          {#each [Mic, Share2, Star, Ellipsis] as Icon, index (index)}
            <span class={PAGE_ACTION_CLASS}><Icon class="size-4" strokeWidth={PAGE_ACTION_ICON_STROKE_WIDTH} /></span>
          {/each}
          <span class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground"><Settings2 size={14} strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
          <span class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground"><Settings size={14} strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
        </span>
      </div>
    {/if}

    <!-- The Characters page, scrolled down to its Cast database. -->
    <div bind:this={pageViewport} data-cursor="notes-page" class="relative min-h-0 flex-1 overflow-hidden">
      <div bind:this={pageContent} data-cursor={NOTES_PAGE_CONTENT_TARGET} style:transform={scrollPx > 0 ? `translateY(${-scrollPx}px)` : undefined}>
        <div class="mx-auto flex w-full max-w-208 flex-col pt-3 pb-12" style:padding-inline={`${editorPad}px`}>
          <div class="min-w-0 pb-5" data-scene-hover="title">
            <!-- A phone always shows the title's actions, and the desktop while the pointer is over the title. -->
            <div class={cn("-ml-1.5 flex min-h-8 flex-wrap items-center gap-1.5", !mobileShell && !hovered("title") && "opacity-0")}>
              {#each TITLE_ACTIONS as action (action.label)}
                <span class={cn("inline-flex max-w-full items-center gap-1.5 rounded-md px-1.5 py-1 text-[0.8rem] text-muted-foreground", mobileShell && "min-h-12")}>
                  <action.Icon class="size-3.5" />
                  <span class="truncate">{t(action.label)}</span>
                </span>
              {/each}
            </div>
            <h1 class="notes-editor-page-title block w-full min-w-0 font-bold leading-[1.2] break-words text-foreground">{pageName}</h1>
          </div>

          <!-- The page's first line, a paragraph until Quote in its context menu turns it into a quote. -->
          <div data-scene-hover="block:quote" class={blockClass("quote")}>
            <div class="relative min-w-0 flex-1">
              <div class={cn(notesRichTextPreviewClass(quoteLineType), "overflow-visible")}>{quoteParts.before}<span bind:this={quoteWord} data-cursor="notes-quote-word" class={cn("relative", quoteWordSelected && "bg-(--selection-background)")}>{quoteParts.word}{#if quoteWordSelected}<span aria-hidden="true" class="pointer-events-none absolute top-full left-0 size-3 -translate-x-full rounded-full rounded-tr-none bg-(--selection-handle)"></span><span aria-hidden="true" class="pointer-events-none absolute top-full left-full size-3 rounded-full rounded-tl-none bg-(--selection-handle)"></span>{/if}</span>{quoteParts.after}</div>
            </div>
          </div>

          <!-- The blocks below it, as the editor draws them while none is being edited. -->
          {#each PAGE_BLOCKS as block (block.text)}
            {@const marker = notesBlockMarker(block.type)}
            <div data-scene-hover={`block:${block.text}`} class={blockClass(block.text)}>
              {#if marker}
                <div class="notes-editor-body-text min-w-5 shrink-0 select-none whitespace-nowrap py-1 text-right leading-normal text-muted-foreground">{marker}</div>
              {/if}
              <div class="relative min-w-0 flex-1">
                <div class={notesRichTextPreviewClass(block.type)}>{t(`vaultSetup.notes.${block.text}`)}</div>
              </div>
            </div>
          {/each}

          <!-- The empty line below them, where the heading shortcut is typed, which turns into a heading once its space is. -->
          <div data-scene-hover="block:line" class={blockClass("line")}>
            <div class="relative min-w-0 flex-1" data-cursor="notes-line">
              <div class={notesRichTextPreviewClass(headingAdded ? NOTES_HEADING_TYPE : "paragraph")}>{ZERO_WIDTH_SPACE}{headingText}{#if headingCaretOn}<WelcomeCaret />{/if}</div>
            </div>
          </div>

          <!-- The paragraph Enter starts below the heading. -->
          {#if paragraphShown}
            <div data-scene-hover="block:paragraph" class={blockClass("paragraph")}>
              <div class="relative min-w-0 flex-1">
                <div class={notesRichTextPreviewClass("paragraph")}>{ZERO_WIDTH_SPACE}{paragraphText}{#if paragraphCaretOn}<WelcomeCaret />{/if}</div>
              </div>
            </div>
          {/if}

          <!-- The line Enter starts below the paragraph, where the slash is typed, which turns into a callout once Callout is accepted. -->
          {#if slashLineShown && calloutAdded}
            <NotesCalloutEmbeddedRow layers={CALLOUT_LAYERS}>
              {#snippet body()}
                <div data-scene-hover="block:slash" class={cn("notes-callout-surface flex min-w-0 items-start rounded-md pr-2", hovered("block:slash") && "bg-accent/50")}>
                  <span class="notes-callout-icon flex size-6 shrink-0 items-center justify-center rounded">
                    <NotesPageIcon icon={CALLOUT.icon} size={16} class="notes-callout-icon-glyph" />
                  </span>
                  <div class="relative min-w-0 flex-1">
                    <div class={notesRichTextPreviewClass("callout")}>{ZERO_WIDTH_SPACE}{lineText}{#if lineCaretOn}<WelcomeCaret />{/if}</div>
                  </div>
                </div>
              {/snippet}
            </NotesCalloutEmbeddedRow>
          {:else if slashLineShown}
            <div data-scene-hover="block:slash" class={blockClass("slash")}>
              <div class="relative min-w-0 flex-1">
                <div class={notesRichTextPreviewClass("paragraph")}><span bind:this={slashAnchor}>{ZERO_WIDTH_SPACE}</span>{lineText}{#if lineCaretOn}<WelcomeCaret />{/if}</div>
              </div>
            </div>
          {/if}

          <div bind:this={database} class="my-5 space-y-1">
            <div class="flex min-w-0 items-center gap-2 pl-1">
              <span class="flex min-h-10 min-w-0 flex-1 items-center text-[1.4rem] leading-tight font-semibold"><span class="truncate">{t("vaultSetup.notes.database")}</span></span>
              <span class="inline-flex h-8 shrink-0 items-center rounded px-2 text-muted-foreground"><Ellipsis class="size-3.5 shrink-0" strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
            </div>

            <!-- The database toolbar: its views and the button that adds one, its settings, and New. -->
            <div class="flex min-w-0 flex-wrap items-center gap-1 py-1">
              <span class="flex min-w-0 flex-1 items-center gap-1 overflow-hidden">
                <span
                  data-scene-hover="tab:table"
                  class={cn(
                    "inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md px-2 text-[0.866667rem] font-medium",
                    !boardActive ? "bg-accent text-foreground" : hovered("tab:table") ? "bg-accent/60 text-foreground" : "text-muted-foreground",
                  )}
                >
                  <Table2 class="size-4" strokeWidth={TOOL_ICON_STROKE_WIDTH} />{t("notes.databaseViewTable")}
                </span>
                <span
                  data-cursor="notes-board-tab"
                  data-scene-hover="tab:board"
                  class={cn(
                    "relative inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md px-2 text-[0.866667rem] font-medium",
                    boardActive ? "bg-accent text-foreground" : hovered("tab:board") ? "bg-accent/60 text-foreground" : "text-muted-foreground",
                  )}
                >
                  <Columns3 class="size-4" strokeWidth={TOOL_ICON_STROKE_WIDTH} />{t("notes.databaseViewBoard")}
                </span>
                <span class="inline-flex h-8 shrink-0 items-center rounded px-2 text-muted-foreground"><Plus class="size-3.5 shrink-0" strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
              </span>
              <span class="inline-flex size-8 shrink-0 items-center justify-center rounded-md text-muted-foreground"><SlidersHorizontal class="size-4" /></span>
              <span class="inline-flex shrink-0 items-center rounded-md bg-primary text-primary-foreground">
                <span class="flex min-h-8 items-center rounded-l-md px-3 text-[0.866667rem] font-medium">{t("notes.databaseNew")}</span>
                <span class="h-5 w-px bg-primary-foreground/25"></span>
                <span class="inline-flex h-8 items-center rounded px-2"><ChevronDown class="size-3.5 shrink-0 text-muted-foreground" strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
              </span>
            </div>

            <!-- The Table and Board views share one place, so the block keeps the taller one's height as they switch. -->
            <div class="grid">
              <div
                class="relative min-w-0 overflow-hidden pt-2 [grid-area:1/1]"
                style:margin-left={`${-tableHang}px`}
                style:visibility={boardShown >= 1 ? "hidden" : undefined}
                style:opacity={boardShown > 0 ? 1 - boardShown : undefined}
              >
                <CollectionRow template={TABLE_TEMPLATE} gutter={TABLE_GUTTER} header dividerTop data-scene-hover="row:header">
                  <div class="flex items-center justify-center self-stretch">
                    {#if mobileShell || hovered("row:header")}{@render selectionBox()}{/if}
                  </div>
                  <div></div>
                  <CollectionCell class="gap-1.5">
                    {#if preferences.notesShowPropertyIcons}<CollectionPropertyIcon kind="title" class="size-3.5 shrink-0 text-muted-foreground" />{/if}
                    <span class="truncate">{t("vaultSetup.notes.name")}</span>
                  </CollectionCell>
                  <CollectionCell class="gap-1.5">
                    {#if preferences.notesShowPropertyIcons}<CollectionPropertyIcon kind="select" class="size-3.5 shrink-0 text-muted-foreground" />{/if}
                    <span class="truncate">{t("vaultSetup.notes.role")}</span>
                  </CollectionCell>
                  <div class="grid min-h-(--collection-table-row-height) min-w-0 items-center justify-items-start self-stretch text-muted-foreground">
                    <span class="grid size-9 place-items-center"><Plus size={14} strokeWidth={1.75} class="size-3.5" /></span>
                  </div>
                </CollectionRow>

                {#each rows as row (row.key)}
                  {@const added = row.key === NOTES_NEW_CHARACTER}
                  {@const editing = added && nameFocused}
                  <CollectionRow template={TABLE_TEMPLATE} gutter={TABLE_GUTTER} data-scene-hover={`row:${row.key}`} style={rowStyle(row.key)}>
                    <div class="flex h-full items-center justify-center">
                      {#if mobileShell || rowHovered(row.key)}{@render selectionBox()}{/if}
                    </div>
                    <div class="flex items-center justify-center self-stretch">
                      {#if mobileShell || rowHovered(row.key)}
                        <span class="flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground"><ChevronRight class="size-3.5" strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
                      {/if}
                    </div>
                    <CollectionCell data-scene-hover={`cell:${row.key}:name`} style={cellBackground(`cell:${row.key}:name`, added ? "name" : null)}>
                      <span class="flex h-8 w-full min-w-0 items-center rounded-sm border border-transparent px-1">
                        {#if editing}
                          <span class="min-w-0 truncate text-foreground">{nameDraft}{#if caretOn}<WelcomeCaret />{/if}</span>
                        {:else}
                          <span class="truncate text-foreground">{characterName(row.key)}</span>
                        {/if}
                      </span>
                      {#if !editing && mobileShell}
                        <span class="ml-1 flex h-6 shrink-0 items-center rounded-md border border-border bg-popover px-1.5 text-[0.75rem] text-popover-foreground">{t("collections.property.open")}</span>
                      {:else if !editing && rowHovered(row.key)}
                        <span class="absolute top-1/2 right-1 z-10 flex h-6 -translate-y-1/2 items-center gap-1 rounded-md border border-border bg-popover px-1.5 text-[0.75rem] text-popover-foreground">
                          <PanelRight class="size-3.5" aria-hidden="true" /><span>{t("collections.property.open")}</span>
                        </span>
                      {/if}
                    </CollectionCell>
                    <CollectionCell data-scene-hover={`cell:${row.key}:role`} style={cellBackground(`cell:${row.key}:role`, added ? "role" : null)}>
                      {#if added}<div bind:this={roleCell} data-cursor="notes-role" class="absolute inset-0"></div>{/if}
                      <span class="relative flex h-7 w-full min-w-0 items-center gap-2 rounded-md px-1.5">
                        <span class="flex min-w-0 flex-1 items-center gap-1.5">
                          {#if row.role}{@render dot(row.role)}{/if}
                          <span class="truncate text-foreground">{roleName(row.role)}</span>
                        </span>
                        <ChevronDown size={13} strokeWidth={2} class="shrink-0 text-muted-foreground" />
                      </span>
                    </CollectionCell>
                    <div></div>
                  </CollectionRow>
                {/each}

                <!-- The table's New page row, as its quick add draws it closed. -->
                <CollectionRow template={TABLE_TEMPLATE} gutter={TABLE_GUTTER} data-scene-hover="row:new" style={!tableHoverHeld && hovered("row:new") ? "--collection-row-hover: var(--collection-row-highlight);" : undefined}>
                  <span class={cn("col-span-full grid min-h-(--collection-table-row-height) grid-cols-subgrid items-center text-left text-collection", !tableHoverHeld && hovered("row:new") ? "text-foreground" : "text-muted-foreground")}>
                    <span class="flex min-w-0 items-center gap-2 px-2" style:grid-column="3 / -1">
                      <Plus class="size-4 shrink-0" />
                      <span class="relative min-w-0" data-cursor="notes-new-row">
                        <span class="block truncate">{t("notes.databaseNewPage")}</span>
                      </span>
                    </span>
                  </span>
                </CollectionRow>
                <!-- Room for the row the scene adds, kept from the start so the page scrolls to where the table ends up. -->
                {#if !rowAdded}<div class="min-h-(--collection-table-row-height)" aria-hidden="true"></div>{/if}
              </div>

              <!-- The Board view, with a column for each role, scrolled sideways as the board scrolls past the columns that do not fit. -->
              <div
                bind:this={boardViewport}
                data-cursor="notes-board"
                class="min-w-0 overflow-hidden pt-2 @container [grid-area:1/1]"
                style:visibility={boardShown <= 0 ? "hidden" : undefined}
                style:opacity={boardShown > 0 && boardShown < 1 ? boardShown : undefined}
              >
                <div bind:this={boardTrack} data-cursor={NOTES_BOARD_TRACK_TARGET} class="relative flex min-w-0 gap-3 py-2" style:transform={boardScrollPx > 0 ? `translateX(${-boardScrollPx}px)` : undefined}>
                {#each columns as column (column.role ?? "empty")}
                  <div
                    bind:this={boardColumns[column.role ?? "empty"]}
                    class="scene-board-column flex min-h-56 shrink-0 flex-col rounded-lg border border-transparent bg-muted/20 p-1"
                  >
                    <div class="flex min-h-10 min-w-0 items-center gap-2 px-2">
                      <span class="min-w-0 flex-1">{@render badge(column.role)}</span>
                      <span class="text-[0.8rem] text-muted-foreground tabular-nums">{formatNumber(localization.locale, column.cards.length)}</span>
                      {@render actionsTrigger()}
                    </div>
                    <div class="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto px-1 pb-1 [scrollbar-gutter:stable]">
                      {#each column.cards as entry (entry.key)}
                        {@render card(entry)}
                      {:else}
                        <p class="rounded-md border border-dashed border-border px-3 py-5 text-[0.8rem] text-muted-foreground">{t("notes.databaseRowsEmpty")}</p>
                      {/each}
                      <div class="mt-1 shrink-0">
                        <span
                          data-scene-hover={`add-card:${column.role ?? "empty"}`}
                          class={cn(
                            "flex min-h-(--collection-table-row-height) w-full min-w-0 items-center gap-2 rounded-md px-2 text-left text-collection",
                            hovered(`add-card:${column.role ?? "empty"}`) ? "bg-accent/40 text-foreground" : "text-muted-foreground",
                          )}
                        >
                          <Plus class="size-4 shrink-0" /><span class="truncate">{t("notes.databaseBoardAddCard")}</span>
                        </span>
                      </div>
                    </div>
                  </div>
                {/each}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- The new row's role options, as its select lists them. It stays laid out while hidden so its size is known. -->
    <div
      bind:this={roleMenu}
      data-scene-cover
      class="surface-floating surface-floating-body absolute z-40 w-44"
      style:left={`${menuPlace?.left ?? 0}px`}
      style:top={`${(menuPlace?.top ?? 0) - TOP_BAR_H}px`}
      style:min-width={menuPlace ? `${menuPlace.minWidth}px` : undefined}
      style:visibility={menuPlace ? undefined : "hidden"}
    >
      {#each [null, ...NOTES_ROLE_ORDER] as role (role ?? "empty")}
        {@const picked = role === NOTES_NEW_ROLE}
        <span
          data-cursor={picked ? "notes-role-option" : undefined}
          data-scene-hover={`option:${role ?? "empty"}`}
          class={cn("menu-item relative justify-between gap-3", optionHovered(role) && "bg-accent")}
        >
          <span class="flex min-w-0 flex-1 items-center gap-1.5">
            {#if role}{@render dot(role)}{/if}
            <span class="truncate">{roleName(role)}</span>
          </span>
          {#if role === newRole}<Check size={12} strokeWidth={2.5} class="shrink-0" />{/if}
        </span>
      {/each}
    </div>
  </div>

  <!--
    The slash menu, as the editor lists its commands for the query after the slash. The canvas contains its layout, so
    the fixed place the editor gives the menu lands on the canvas rather than the window.
  -->
  <div bind:this={slashMenu} data-scene-cover class="surface-floating fixed top-0 left-0 z-50 flex w-floating-lg flex-col overflow-hidden" style={slashMenuStyle}>
    <div class="flex shrink-0 items-center gap-2 border-b border-border px-3 py-2 text-muted-foreground">
      <Search class="size-4 shrink-0" />
      <span class="truncate">{typedQuery || t("notes.slashSearch")}</span>
    </div>
    <div bind:this={slashScroll} class="min-h-0 overflow-y-auto overscroll-contain" use:scrollEdgeFadeAction>
      <div class="surface-floating-body">
        {#each slashGroups as group (group.label)}
          <div class="menu-label">{group.label}</div>
          {#each group.items as item (item.key)}
            {@const Icon = notesSlashCommandIcon(item.command)}
            {@const hint = notesSlashCommandHint(item.command)}
            {@const picked = item.command.kind === "block" && item.command.blockType === "callout"}
            <span
              data-cursor={picked ? NOTES_SLASH_CALLOUT_TARGET : undefined}
              class="menu-item relative"
              data-highlighted={item.key === slashActiveKey ? "" : undefined}
            >
              {#if item.command.kind === "color"}
                <span class="notes-color-swatch" style={notesBlockColorSwatchStyle(item.command.color)}>A</span>
              {:else if Icon}
                <Icon class="size-4 shrink-0" />
              {/if}
              <span class="min-w-0 flex-1 truncate">{notesSlashCommandLabel(item.command, t)}</span>
              {#if hint}<span class="text-panel-detail text-muted-foreground">{hint}</span>{/if}
            </span>
          {/each}
        {/each}
      </div>
    </div>
    <span class="flex min-h-(--panel-row-height) w-full shrink-0 items-center justify-between border-t border-border px-3 py-2 text-left">
      {t("notes.slashClose")}<kbd class="text-panel-detail text-muted-foreground">Esc</kbd>
    </span>
  </div>

  <!--
    The first line's context menu, as the editor lists it at a right click or a long press, and its Paragraph submenu,
    both placed on the canvas as the slash menu is and kept laid out while closed so their sizes are known.
  -->
  <div
    bind:this={contextMenu}
    data-scene-cover
    class="surface-floating fixed top-0 left-0 z-50 flex w-floating-sm flex-col overflow-hidden"
    style:left={contextPlace ? `${contextPlace.root.left}px` : undefined}
    style:top={contextPlace ? `${contextPlace.root.top}px` : undefined}
    style:width={contextPlace ? `${contextPlace.root.width}px` : undefined}
    style:max-height={contextPlace ? `${contextPlace.root.maxHeight}px` : undefined}
    style:visibility={contextOpen && contextPlace ? undefined : "hidden"}
  >
    <div class="surface-floating-body min-h-0 flex-1 overflow-y-auto">
      {@render contextRow("open-link", LinkIcon, t("notes.openLinkEditor"), false)}
      {@render contextRow("copy-link", LinkIcon, t("notes.copyBlockLink"), true)}
      <div class="menu-separator"></div>
      {@render contextRow("format", Palette, t("notes.contextMenuFormat"), contextHasSelection, true)}
      <span
        bind:this={contextParagraph}
        data-cursor="notes-context-paragraph"
        data-scene-hover="context:paragraph"
        class="menu-item relative"
        data-highlighted={(mobileShell ? notesContextParagraphHighlighted(elapsed) : submenuOpen || hovered("context:paragraph")) ? "" : undefined}
      >
        <Pilcrow class="size-4 shrink-0" />
        <span class="flex-1">{t("notes.contextMenuParagraph")}</span>
        <ChevronRight class="size-4 shrink-0" />
      </span>
      {@render contextRow("insert", List, t("notes.contextMenuInsert"), true, true)}
      {@render contextRow("comment", MessageSquare, t("notes.inlineComment"), contextHasSelection)}
      {@render contextRow("suggestion", PencilLine, t("notes.inlineSuggestion"), contextHasSelection)}
      <div class="menu-separator"></div>
      {@render contextRow("cut", Scissors, t("notes.cutSelection"), contextHasSelection)}
      {@render contextRow("copy", Copy, t("notes.copySelection"), contextHasSelection)}
      {@render contextRow("paste", ClipboardPaste, t("notes.pasteSelection"), true)}
      {@render contextRow("paste-plain", ClipboardPaste, t("notes.contextMenuPastePlainText"), true)}
    </div>
  </div>

  <div
    bind:this={contextSubmenu}
    data-scene-cover
    class="surface-floating fixed top-0 left-0 z-60 flex flex-col overflow-hidden"
    style:left={contextPlace ? `${contextPlace.submenu.x}px` : undefined}
    style:top={contextPlace ? `${contextPlace.submenu.y}px` : undefined}
    style:width={`${NOTES_TEXT_CONTEXT_SUBMENU_WIDTH}px`}
    style:max-height={`min(26rem, ${Math.max(0, canvasH - 16)}px)`}
    style:visibility={submenuOpen && contextPlace ? undefined : "hidden"}
  >
    <div bind:this={contextSubmenuBody} data-cursor={NOTES_SUBMENU_TARGET} class="surface-floating-body min-h-0 flex-1 overflow-y-auto">
      <div data-cursor={NOTES_SUBMENU_LIST_TARGET} style:transform={submenuScrollPx > 0 ? `translateY(${-submenuScrollPx}px)` : undefined}>
        {#each NOTES_TEXT_CONTEXT_PARAGRAPH_ITEMS as item (item.type)}
          {@const Icon = item.icon}
          {@const picked = item.type === "quote"}
          <span
            data-cursor={picked ? "notes-context-quote" : undefined}
            data-scene-hover={`context-sub:${item.type}`}
            class="menu-item relative"
            data-highlighted={(mobileShell ? picked && notesContextQuoteHighlighted(elapsed) : hovered(`context-sub:${item.type}`)) ? "" : undefined}
          >
            <Icon class="size-4 shrink-0" />
            <span class="min-w-0 flex-1 truncate">{t(item.labelKey)}</span>
            {#if item.type === "paragraph"}<Check class="size-3.5 shrink-0" />{/if}
          </span>
        {/each}
      </div>
    </div>
  </div>
{/snippet}

<div class="rounded-3xl bg-foreground/6 p-1.5">
  <div
    bind:this={canvas}
    class="relative flex flex-col overflow-hidden rounded-2xl bg-(--cal-bg) text-foreground"
    style:contain="layout"
    style:width={`${canvasW}px`}
    style:height={`${canvasH}px`}
  >
    {#if mobileShell}
      <!-- The phone's page over the sidebar a swipe uncovers, and its bottom bar in the Projects section. -->
      <WelcomePhoneDrawers sidebar={phoneSidebar} sidebarShown={notesSidebarShown(elapsed)}>
        <WelcomePhoneTopBar height={TOP_BAR_H} place={pageName} />
        {@render notesPage()}
      </WelcomePhoneDrawers>
      <WelcomePhoneBottomBar current="projects" />
    {:else}
      <!-- The title bar's tabs, with the project's Notes showing, and its utilities, over the explorer and the page. -->
      <WelcomeTitleBar height={TOP_BAR_H} endPadding={TITLE_BAR_END_PX} tabs={titleTabs} />
      <div class="flex min-h-0 flex-1">
        <WelcomeExplorer items={explorerItems} searchLabel={t("notes.searchLabel")} tools={explorerTools} canvasWidth={canvasW} expanded={explorerExpanded} {hovered} />
        {@render notesPage()}
      </div>
    {/if}

    <!--
      The desktop note navigator, as the header opens it on the page's place: below it with the folder's panel beside its
      row, both kept laid out while closed so their sizes are known.
    -->
    {#if !mobileShell}
      <div bind:this={navPanel} data-scene-cover class="project-picker-panel surface-floating fixed top-0 left-0 z-80 flex min-h-0 flex-col overflow-hidden" style={navPanelStyle}>
        {@render navigatorBody(navigatorRoot, true)}
      </div>
      <div bind:this={navChild} data-scene-cover class="project-picker-panel surface-floating fixed top-0 left-0 z-80 flex min-h-0 flex-col overflow-hidden" style={navChildStyle}>
        {@render navigatorBody(navigatorFolder, false)}
      </div>
    {/if}

    <WelcomeCursor
      script={cursorScript}
      elapsed={realElapsed}
      width={canvasW}
      kind={mobileShell ? "touch" : "pointer"}
      bind:position={cursorPoint}
    />
  </div>
</div>

<style>
  /* A board column keeps its width, as the board sizes it, so columns that do not fit scroll rather than shrink. */
  .scene-board-column {
    width: min(18rem, calc(100cqw - 0.5rem));
    max-height: 36rem;
  }

  /* The callout's row inside its background, as the editor draws a callout block. */
  .notes-callout-surface {
    min-height: 2.25rem;
    padding-block: 0.2rem;
    gap: var(--notes-callout-inset, 0.75rem);
  }

  .notes-callout-surface :global(.notes-callout-icon) {
    margin-top: calc(0.75rem * var(--font-scale) - 0.5rem);
  }

  .notes-callout-surface :global(.notes-callout-icon-glyph) {
    transform: scale(var(--font-scale));
  }

  /* The slash menu's color swatch, as the editor's slash menu draws it. */
  .notes-color-swatch {
    display: inline-flex;
    width: 1rem;
    height: 1rem;
    flex-shrink: 0;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--notes-color-swatch-border);
    border-radius: 0.25rem;
    background: var(--notes-color-swatch-bg);
    color: var(--notes-color-swatch-fg);
    font-size: calc(0.65rem * var(--type-scale));
    font-weight: 600;
    line-height: 1;
  }
</style>
