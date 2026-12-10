import { invoke } from "@tauri-apps/api/core";
import { ensureDbUrl } from "$lib/api/db";

/** Kinds of places the search tab finds. Notes folders and pages come from the vault database, the rest from the client. */
export const SEARCH_PLACE_KINDS = ["kind", "group", "project", "channel", "folder", "page"] as const;
export type SearchPlaceKind = (typeof SEARCH_PLACE_KINDS)[number];

/** A place the client lists from its own stores, already filtered to what the sidebar shows. */
export interface SearchClientPlace {
  kind: Extract<SearchPlaceKind, "kind" | "group" | "project" | "channel">;
  id: string;
  title: string;
  /** Key of the place that holds it, such as `group:{id}` for a project or `project:{id}` for a channel. */
  parent: string | null;
  /** Archived or inactive places rank below the others. */
  dimmed: boolean;
}

/** How strongly a place was used, keyed as `{kind}:{id}`. */
export interface SearchPlaceWeight {
  key: string;
  weight: number;
}

export interface SearchQuery {
  query: string;
  /** Key of the place to search inside, or null for every place. */
  scope: string | null;
  /** Places the person picked before for this typed text. */
  boosts: readonly SearchPlaceWeight[];
  limit?: number;
}

export interface SearchResult {
  key: string;
  kind: SearchPlaceKind;
  id: string;
  title: string;
  /** Titles of the places above it, outermost first, below the scope. */
  path: string[];
  projectId: string | null;
  /** UTF-16 ranges of the title that the query matched. */
  highlights: Array<readonly [number, number]>;
  dimmed: boolean;
  hasChildren: boolean;
}

export interface SearchResults {
  results: SearchResult[];
  /** The scope is not in the index anymore. */
  scopeMissing: boolean;
}

/** Build the key the search index gives a place. */
export function searchPlaceKey(kind: SearchPlaceKind, id: string): string {
  return `${kind}:${id}`;
}

/** Open a search session over the vault, replacing one with the same id. */
export async function openSearchSession(
  sessionId: string,
  places: readonly SearchClientPlace[],
  weights: readonly SearchPlaceWeight[],
): Promise<void> {
  await invoke("navigation_search_open", { dbUrl: await ensureDbUrl(), sessionId, places, weights });
}

/** Replace the client places of an open session. */
export async function updateSearchSession(sessionId: string, places: readonly SearchClientPlace[]): Promise<void> {
  await invoke("navigation_search_update", { sessionId, places });
}

/** Search an open session. */
export async function querySearchSession(sessionId: string, request: SearchQuery): Promise<SearchResults> {
  return parseSearchResults(await invoke<unknown>("navigation_search_query", { sessionId, request }));
}

/** Close a session; closing one that is gone does nothing. */
export async function closeSearchSession(sessionId: string): Promise<void> {
  await invoke("navigation_search_close", { sessionId });
}

/** Whether an error says the session is gone, so the caller opens it again. */
export function isMissingSearchSession(error: unknown): boolean {
  return String(error).includes("navigation search session not found");
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isPlaceKind(value: unknown): value is SearchPlaceKind {
  return typeof value === "string" && (SEARCH_PLACE_KINDS as readonly string[]).includes(value);
}

function parseRange(value: unknown): readonly [number, number] {
  if (!Array.isArray(value) || value.length !== 2) throw new Error("Invalid search highlight");
  const [start, end] = value as unknown[];
  if (!Number.isInteger(start) || !Number.isInteger(end) || (start as number) < 0 || (end as number) < (start as number)) {
    throw new Error("Invalid search highlight");
  }
  return [start as number, end as number];
}

function parseResult(value: unknown): SearchResult {
  if (!isRecord(value)) throw new Error("Invalid search result");
  const { key, kind, id, title, path, projectId, highlights, dimmed, hasChildren } = value;
  if (typeof key !== "string" || !isPlaceKind(kind) || typeof id !== "string" || typeof title !== "string"
    || !Array.isArray(path) || !path.every((entry) => typeof entry === "string")
    || (projectId !== null && typeof projectId !== "string") || !Array.isArray(highlights)
    || typeof dimmed !== "boolean" || typeof hasChildren !== "boolean") {
    throw new Error("Invalid search result");
  }
  return {
    key, kind, id, title, path: path as string[], projectId, highlights: highlights.map(parseRange), dimmed, hasChildren,
  };
}

/** Validate the search command's response. */
export function parseSearchResults(value: unknown): SearchResults {
  if (!isRecord(value) || !Array.isArray(value.results) || typeof value.scopeMissing !== "boolean") {
    throw new Error("Invalid search results");
  }
  return { results: value.results.map(parseResult), scopeMissing: value.scopeMissing };
}
