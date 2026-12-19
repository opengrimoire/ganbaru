/** Creates the default content of a new vault through the ordinary commands, named in the app's current language. */

import { createMusicPlaylist, MusicLibraryApiError } from "$lib/api/music-library";
import { createQuickNoteTag, QuickNoteTagError } from "$lib/api/quick-notes";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { DEFAULT_MUSIC_PLAYLISTS } from "$lib/music/playlists/default-playlists";
import { QUICK_NOTE_DEFAULT_TAGS } from "$lib/quick-notes/default-tags";
import { createNewVaultDefaults, newVaultDefaultsStorage } from "./new-vault-defaults";
import { getActiveVaultInfo } from "./state";

/**
 * Creates the default tags and playlists still pending in the active vault. Call it once localization is set and just
 * before the app opens, so a starter vault that a synced copy replaces during onboarding never gets them.
 */
export async function createPendingNewVaultDefaults(): Promise<void> {
  const vault = await getActiveVaultInfo();
  if (!vault) return;
  const { t } = getLocalization();
  const storage = newVaultDefaultsStorage();
  await createNewVaultDefaults(storage, "quick-note-tags", vault.vaultId, {
    items: QUICK_NOTE_DEFAULT_TAGS,
    create: async (tag) => {
      await createQuickNoteTag(crypto.randomUUID(), t(`quickNotes.defaultTags.${tag.key}`), tag.color, tag.background);
    },
    alreadyExists: (error) => error instanceof QuickNoteTagError && error.code === "duplicate_name",
  });
  await createNewVaultDefaults(storage, "music-playlists", vault.vaultId, {
    items: DEFAULT_MUSIC_PLAYLISTS,
    create: async (playlist) => {
      await createMusicPlaylist({
        id: playlist.id,
        name: t(`music.builder.defaultPlaylist.${playlist.key}`),
        icon: playlist.icon,
        shuffleEnabled: true,
        mixEnabled: false,
        repeatMode: "all",
        createdAtMs: Date.now(),
      });
    },
    alreadyExists: (error) => error instanceof MusicLibraryApiError && error.code === "conflict",
  });
}
