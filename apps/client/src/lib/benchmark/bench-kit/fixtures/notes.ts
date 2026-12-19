/**
 * Deterministic Notes page data for frontend count benches.
 *
 * Builds a loaded page in the shape `notes_open_page` returns and the Notes tree projection receives
 * (`NotesLoadedPage`): paragraph blocks grouped as one root paragraph followed by its nested child paragraphs, so the
 * page has many parents the way a real outline does. Every ID, time, and text is derived from the block index.
 * Nothing here is used by the app; it is imported only by bench files.
 */
import { createBlockWrite } from "$lib/notes/blocks/factory";
import type { NotesBlock, NotesLoadedPage, NotesPage, NotesParent } from "$lib/notes/types";

/** Shape of the generated page. */
export interface NotesPageFixtureOptions {
  /** Blocks on the page, roots and children together. Rounded down to whole groups. */
  blockCount: number;
  /** Child paragraphs nested under each root paragraph. Defaults to 4, which makes groups of 5 blocks. */
  childrenPerRoot?: number;
}

/** A generated page and the IDs a bench addresses. */
export interface NotesPageFixture {
  /** The page as the native open call returns it. */
  loaded: NotesLoadedPage;
  pageId: string;
  /** Every block in document order. */
  blocks: readonly NotesBlock[];
  /** Root paragraphs, each a parent of its group. */
  rootIds: readonly string[];
  /** Parents that hold children: the page and every root paragraph. */
  parentCount: number;
}

const FIXED_TIME = "2026-07-10T12:00:00.000Z";
const FIXED_REVISION = "0".repeat(64);

/** A UUID v4 shaped ID that encodes `kind` and `index`, stable across runs. */
function fixtureId(kind: number, index: number): string {
  return `00000000-0000-4000-8${kind.toString(16).padStart(3, "0")}-${index.toString(16).padStart(12, "0")}`;
}

function fixturePage(pageId: string): NotesPage {
  return {
    object: "page",
    id: pageId,
    created_time: FIXED_TIME,
    last_edited_time: FIXED_TIME,
    parent: { type: "workspace", workspace: true },
    folder_id: null,
    project_id: null,
    in_trash: false,
    archived: false,
    icon: null,
    cover: null,
    properties: {},
    url: null,
    public_url: null,
    source_provider: null,
    source_object_id: null,
    source_workspace_id: null,
    source_last_edited_time: null,
  };
}

function fixtureParagraph(id: string, parent: NotesParent, text: string, hasChildren: boolean): NotesBlock {
  const write = createBlockWrite(id, "paragraph", text);
  if (write.type !== "paragraph") throw new Error("Notes fixture expects a paragraph write");
  return {
    object: "block",
    id,
    parent,
    created_time: FIXED_TIME,
    last_edited_time: FIXED_TIME,
    has_children: hasChildren,
    in_trash: false,
    archived: false,
    edit_revision: FIXED_REVISION,
    source_provider: null,
    source_object_id: null,
    source_last_edited_time: null,
    type: "paragraph",
    paragraph: write.paragraph,
  };
}

/**
 * Build a loaded Notes page of `blockCount` paragraphs.
 *
 * Blocks come in groups: a root paragraph under the page, then `childrenPerRoot` paragraphs under that root. Blocks
 * are listed in document order, which is the order the native page read returns.
 *
 * @param options Size and grouping.
 * @returns The loaded page and its IDs.
 */
export function createNotesPageFixture(options: NotesPageFixtureOptions): NotesPageFixture {
  const childrenPerRoot = options.childrenPerRoot ?? 4;
  const groupSize = childrenPerRoot + 1;
  const groups = Math.floor(options.blockCount / groupSize);
  if (groups < 1) throw new Error("Notes fixture needs room for at least one group");
  const pageId = fixtureId(1, 0);
  const pageParent: NotesParent = { type: "page_id", page_id: pageId };
  const blocks: NotesBlock[] = [];
  const rootIds: string[] = [];
  for (let group = 0; group < groups; group += 1) {
    const rootId = fixtureId(2, group);
    rootIds.push(rootId);
    blocks.push(fixtureParagraph(rootId, pageParent, `Section ${group + 1}`, childrenPerRoot > 0));
    for (let child = 0; child < childrenPerRoot; child += 1) {
      const index = group * childrenPerRoot + child;
      blocks.push(fixtureParagraph(
        fixtureId(3, index),
        { type: "block_id", block_id: rootId },
        `Point ${child + 1} of section ${group + 1}`,
        false,
      ));
    }
  }
  return {
    loaded: {
      page: fixturePage(pageId),
      blocks: { object: "list", type: "block", block: {}, results: blocks, next_cursor: null, has_more: false },
    },
    pageId,
    blocks,
    rootIds,
    parentCount: 1 + (childrenPerRoot > 0 ? groups : 0),
  };
}
