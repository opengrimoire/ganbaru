/** Creates the default Quick notes tags of a new vault through the tag commands, named in the app's current language. */

import { createQuickNoteTag, QuickNoteTagError } from "$lib/api/quick-notes";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { defaultTagsStorage, seedDefaultQuickNoteTags } from "./default-tags";

/** Creates the default tags in the active vault `vaultId` if they are still pending there; call it once localization is set. */
export async function seedPendingDefaultQuickNoteTags(vaultId: string): Promise<void> {
  const { t } = getLocalization();
  await seedDefaultQuickNoteTags(defaultTagsStorage(), vaultId, {
    create: async (tag, name) => {
      await createQuickNoteTag(crypto.randomUUID(), name, tag.color, tag.background);
    },
    name: (key) => t(`quickNotes.defaultTags.${key}`),
    alreadyExists: (error) => error instanceof QuickNoteTagError && error.code === "duplicate_name",
  });
}
