import { listenSyncApplied } from "$lib/api/sync";

/** Synced tables whose rows name project picture files; sync reports them when a file arrives too. */
const PICTURE_TABLES: readonly string[] = ["projects", "project_groups"];

let revision = $state(0);
let syncStarted = false;

/**
 * Project and group picture files that sync may deliver after the rows naming them. Avatars read `revision` so a
 * picture that was missing loads once its file is present; the files never change under their names.
 */
export const projectPictureFiles = {
  /** Changes whenever picture files may have arrived. */
  get revision(): number {
    return revision;
  },
};

/** Start reloading avatars when sync applies projects, groups, or their picture files. Idempotent. */
export function startProjectPictureFileSync(): void {
  if (syncStarted) return;
  syncStarted = true;
  void listenSyncApplied((tables) => {
    if (tables.some((table) => PICTURE_TABLES.includes(table))) revision += 1;
  }).catch((error: unknown) => {
    syncStarted = false;
    console.error("Project pictures could not listen for sync", error);
  });
}
