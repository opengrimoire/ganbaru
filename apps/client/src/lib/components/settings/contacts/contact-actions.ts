import { trustKindForDuration } from "$lib/contacts/trust";
import { getPreferences } from "$lib/stores/preferences.svelte";

/** Names a stored row with the revision the person saw. */
export function rowRevision(entry: { id: string; revision: number }): { id: string; expectedRevision: number } {
  return { id: entry.id, expectedRevision: entry.revision };
}

/** What a new contact may do without asking, from the defaults in Settings. */
export function trustDefaults() {
  const preferences = getPreferences();
  return {
    inviteTrust: trustKindForDuration(preferences.contactsInviteTrustDefault),
    messageTrust: trustKindForDuration(preferences.contactsMessageTrustDefault),
  };
}

/** Runs one contacts change; the store records a failure and the page shows it. */
export async function runContactChange(change: () => Promise<void>): Promise<void> {
  try {
    await change();
  } catch {
    // Recorded in `contacts.error`.
  }
}
