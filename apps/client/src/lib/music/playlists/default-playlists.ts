/** The playlists a new vault starts with. They are ordinary playlists once created. */

/** The default playlists, by the keys of their localized names. */
export type DefaultMusicPlaylistKey =
  | "startOfDay"
  | "workFocus"
  | "workGanbare"
  | "breakCalm"
  | "breakActive"
  | "meditate"
  | "exercise"
  | "hygiene"
  | "chores"
  | "cooking"
  | "commute";

/** A default playlist: its name's key, its icon, and the fixed id that keeps a retried creation from duplicating it. */
export interface DefaultMusicPlaylist {
  id: string;
  key: DefaultMusicPlaylistKey;
  icon: string;
}

/** The default playlists in the order the library shows them. */
export const DEFAULT_MUSIC_PLAYLISTS: readonly DefaultMusicPlaylist[] = Object.freeze([
  { id: "playlist-default-start-of-day", key: "startOfDay", icon: "lucide:sunrise" },
  { id: "playlist-default-work-focus", key: "workFocus", icon: "lucide:laptop" },
  { id: "playlist-default-work-ganbare", key: "workGanbare", icon: "lucide:coffee" },
  { id: "playlist-default-break-calm", key: "breakCalm", icon: "lucide:armchair" },
  { id: "playlist-default-break-active", key: "breakActive", icon: "lucide:footprints" },
  { id: "playlist-default-meditate", key: "meditate", icon: "lucide:smile" },
  { id: "playlist-default-exercise", key: "exercise", icon: "lucide:sport-shoe" },
  { id: "playlist-default-hygiene", key: "hygiene", icon: "lucide:bath" },
  { id: "playlist-default-chores", key: "chores", icon: "lucide:shopping-cart" },
  { id: "playlist-default-cooking", key: "cooking", icon: "lucide:apple" },
  { id: "playlist-default-commute", key: "commute", icon: "lucide:bike" },
]);
