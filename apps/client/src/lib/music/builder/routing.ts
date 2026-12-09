import { appNavigationShortcut, type KeyboardModifierState } from "$lib/keyboard-shortcuts";

export type MusicBuilderDestination =
  | { kind: "review" }
  | { kind: "playlists" }
  | { kind: "playlist"; playlistId: string }
  | { kind: "sources" }
  | { kind: "soundscapes" };

export interface MusicBuilderRoute {
  destination: MusicBuilderDestination;
  inspectorItemId: string | null;
}

export interface MusicBuilderHistory {
  current: MusicBuilderRoute;
  backStack: MusicBuilderRoute[];
}

export interface MusicBuilderRouteContext {
  playlistIds: ReadonlySet<string>;
  itemIds?: ReadonlySet<string>;
}

export type MusicBuilderPrimaryDestinationKind = "review" | "playlists" | "sources" | "soundscapes";

export const MUSIC_BUILDER_PRIMARY_DESTINATIONS: readonly MusicBuilderPrimaryDestinationKind[] = [
  "review",
  "playlists",
  "sources",
  "soundscapes",
];

/**
 * Resolves a view shortcut to a primary builder destination, as the workspace tabs do: Alt with a digit picks that
 * view (Alt + 9 the last one) and the platform modifier with Tab, or with Page Up and Page Down, moves to the next or
 * previous view, wrapping around.
 */
export function musicBuilderDestinationForShortcut(
  event: KeyboardModifierState & Pick<KeyboardEvent, "key" | "code" | "isComposing">,
  current: MusicBuilderDestination,
  includeSoundscapes = true,
): MusicBuilderDestination | null {
  const action = appNavigationShortcut(event);
  if (action?.type !== "tab" && action?.type !== "relative-tab") return null;
  const kinds = MUSIC_BUILDER_PRIMARY_DESTINATIONS.filter((kind) => includeSoundscapes || kind !== "soundscapes");
  if (action.type === "tab") {
    const kind = action.index === 8 ? kinds.at(-1) : kinds[action.index];
    return kind ? { kind } : null;
  }
  const currentIndex = kinds.indexOf(current.kind === "playlist" ? "playlists" : current.kind);
  const kind = kinds[(currentIndex + action.direction + kinds.length) % kinds.length];
  return kind ? { kind } : null;
}

/** Returns the shortcut that opens a primary builder destination, in the form tooltips show it. */
export function musicBuilderDestinationShortcut(kind: MusicBuilderDestination["kind"]): string | null {
  const primaryKind = kind === "playlist" ? "playlists" : kind;
  const index = MUSIC_BUILDER_PRIMARY_DESTINATIONS.indexOf(primaryKind);
  return index < 0 ? null : `Alt + ${index + 1}`;
}

export function initialMusicBuilderRoute(
  unreviewedCount: number,
  remembered: MusicBuilderDestination | null,
  context: MusicBuilderRouteContext,
): MusicBuilderHistory {
  const fallback: MusicBuilderDestination = unreviewedCount > 0 ? { kind: "review" } : { kind: "playlists" };
  const destination = remembered && isValidDestination(remembered, context) ? remembered : fallback;
  return { current: { destination, inspectorItemId: null }, backStack: [] };
}

export function pushMusicBuilderRoute(
  history: MusicBuilderHistory,
  route: MusicBuilderRoute,
  context: MusicBuilderRouteContext,
): MusicBuilderHistory {
  const repairedRoute = repairMusicBuilderRoute(route, context);
  if (routeKey(repairedRoute) === routeKey(history.current)) return history;
  return {
    current: repairedRoute,
    backStack: [...history.backStack, history.current].slice(-40),
  };
}

export function backMusicBuilderRoute(
  history: MusicBuilderHistory,
  context: MusicBuilderRouteContext,
): MusicBuilderHistory | null {
  if (history.backStack.length === 0) return null;
  const backStack = [...history.backStack];
  while (backStack.length > 0) {
    const candidate = repairMusicBuilderRoute(backStack.pop()!, context);
    if (isValidDestination(candidate.destination, context)) {
      return { current: candidate, backStack };
    }
  }
  return null;
}

export function repairMusicBuilderHistory(
  history: MusicBuilderHistory,
  context: MusicBuilderRouteContext,
): MusicBuilderHistory {
  return {
    current: repairMusicBuilderRoute(history.current, context),
    backStack: history.backStack.map((route) => repairMusicBuilderRoute(route, context)),
  };
}

export function routeKey(route: MusicBuilderRoute): string {
  const destination = route.destination.kind === "playlist"
    ? `playlist:${route.destination.playlistId}`
    : route.destination.kind;
  return `${destination}:inspector:${route.inspectorItemId ?? "none"}`;
}

function repairMusicBuilderRoute(
  route: MusicBuilderRoute,
  context: MusicBuilderRouteContext,
): MusicBuilderRoute {
  const destination = isValidDestination(route.destination, context)
    ? route.destination
    : { kind: "playlists" } as const;
  const inspectorItemId = route.inspectorItemId
    && (!context.itemIds || context.itemIds.has(route.inspectorItemId))
    ? route.inspectorItemId
    : null;
  return { destination, inspectorItemId };
}

function isValidDestination(
  destination: MusicBuilderDestination,
  context: MusicBuilderRouteContext,
): boolean {
  return destination.kind !== "playlist" || context.playlistIds.has(destination.playlistId);
}
