import { invoke } from "@tauri-apps/api/core";
import { ensureDbUrl } from "$lib/api/db";

/**
 * Kinds of places the search index holds. Groups, projects, project views, and channels come from the client; Notes
 * folders, pages, and databases come from the vault database.
 */
export const SEARCH_PLACE_KINDS = ["app", "group", "project", "view", "channel", "folder", "page", "database"] as const;
export type SearchPlaceKind = (typeof SEARCH_PLACE_KINDS)[number];

/** What a project's content view shows: Notes pages hang from its Notes view, channels from its Chat view. */
export type SearchContentView = "notes" | "chat";

/** A place the client lists from its own stores, already filtered to what the sidebar shows. */
export interface SearchClientPlace {
  kind: Extract<SearchPlaceKind, "app" | "group" | "project" | "view" | "channel">;
  id: string;
  title: string;
  /** Key of the place that holds it, such as `group:{id}` for a project or `view:{id}` for a channel. */
  parent: string | null;
  /** Which of the project's places a content view shows, for views only. */
  hosts: SearchContentView | null;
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
  /** Places the person picked before for this typed text. */
  boosts: readonly SearchPlaceWeight[];
  /** Keys of the places an empty query lists, in this order. */
  recents?: readonly string[];
  limit?: number;
}

/** One place on the route to a result. */
export interface SearchRouteSegment {
  key: string;
  kind: SearchPlaceKind;
  title: string;
  /** UTF-16 ranges of the title that the query matched. */
  highlights: Array<readonly [number, number]>;
}

/** A place a tab can land on: a project view, a channel, a Notes page, or a Notes database. */
export interface SearchResult {
  key: string;
  kind: SearchPlaceKind;
  id: string;
  title: string;
  /** The places that hold it, outermost first. */
  route: SearchRouteSegment[];
  projectId: string | null;
  /** UTF-16 ranges of the title that the query matched. */
  highlights: Array<readonly [number, number]>;
  dimmed: boolean;
}

export interface SearchResults {
  results: SearchResult[];
}

/** Build the key the search index gives a place. */
export function searchPlaceKey(kind: SearchPlaceKind, id: string): string {
  return `${kind}:${id}`;
}

/** Open a search session over the vault, replacing one with the same id. `untitled` names the notes without a title. */
export async function openSearchSession(
  sessionId: string,
  places: readonly SearchClientPlace[],
  weights: readonly SearchPlaceWeight[],
  untitled: string,
): Promise<void> {
  await invoke("navigation_search_open", { dbUrl: await ensureDbUrl(), sessionId, places, weights, untitled });
}

/** Replace the client places of an open session. */
export async function updateSearchSession(sessionId: string, places: readonly SearchClientPlace[]): Promise<void> {
  await invoke("navigation_search_update", { sessionId, places });
}

/** Search an open session. */
export async function querySearchSession(sessionId: string, request: SearchQuery): Promise<SearchResults> {
  return parseSearchResults(await invoke<unknown>("navigation_search_query", { sessionId, request }));
}

/** Something with a name to filter by, such as an open tab. */
export interface NamedItem {
  id: string;
  title: string;
  /** Names of what holds it, outermost first. A word found only here ranks below one found in the title. */
  route: readonly string[];
}

/** The ids of the items `query` finds with the rules of the place search, best first. */
export async function filterNames(items: readonly NamedItem[], query: string): Promise<string[]> {
  return parseNameMatches(await invoke<unknown>("navigation_filter_names", { items, query }));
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

function parseHighlights(value: unknown): Array<readonly [number, number]> {
  if (!Array.isArray(value)) throw new Error("Invalid search highlights");
  return value.map(parseRange);
}

function parseSegment(value: unknown): SearchRouteSegment {
  if (!isRecord(value)) throw new Error("Invalid search route");
  const { key, kind, title, highlights } = value;
  if (typeof key !== "string" || !isPlaceKind(kind) || typeof title !== "string") {
    throw new Error("Invalid search route");
  }
  return { key, kind, title, highlights: parseHighlights(highlights) };
}

function parseResult(value: unknown): SearchResult {
  if (!isRecord(value)) throw new Error("Invalid search result");
  const { key, kind, id, title, route, projectId, highlights, dimmed } = value;
  if (typeof key !== "string" || !isPlaceKind(kind) || typeof id !== "string" || typeof title !== "string"
    || !Array.isArray(route) || (projectId !== null && typeof projectId !== "string") || typeof dimmed !== "boolean") {
    throw new Error("Invalid search result");
  }
  return {
    key, kind, id, title, route: route.map(parseSegment), projectId, highlights: parseHighlights(highlights), dimmed,
  };
}

/** Validate the name filter command's response. */
export function parseNameMatches(value: unknown): string[] {
  if (!Array.isArray(value) || !value.every((id) => typeof id === "string")) throw new Error("Invalid name matches");
  return value;
}

/** Validate the search command's response. */
export function parseSearchResults(value: unknown): SearchResults {
  if (!isRecord(value) || !Array.isArray(value.results)) throw new Error("Invalid search results");
  return { results: value.results.map(parseResult) };
}
