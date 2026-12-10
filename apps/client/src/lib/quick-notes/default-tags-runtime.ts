/** Creates the default Quick notes tags of a new vault through the tag commands, named in the app's current language. */

import { createQuickNoteTag, QuickNoteTagError } from "$lib/api/quick-notes";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { getActiveVaultInfo } from "$lib/vault/state";
import { defaultTagsStorage, seedDefaultQuickNoteTags } from "./default-tags";

/**
 * Creates the default tags in the active vault if they are still pending there. Call it once localization is set and
 * just before the app opens, so a starter vault that a synced copy replaces during onboarding never gets them.
 */
export async function seedPendingDefaultQuickNoteTags(): Promise<void> {
  const vault = await getActiveVaultInfo();
  if (!vault) return;
  const { t } = getLocalization();
  await seedDefaultQuickNoteTags(defaultTagsStorage(), vault.vaultId, {
    create: async (tag, name) => {
      await createQuickNoteTag(crypto.randomUUID(), name, tag.color, tag.background);
    },
    name: (key) => t(`quickNotes.defaultTags.${key}`),
    alreadyExists: (error) => error instanceof QuickNoteTagError && error.code === "duplicate_name",
  });
}
