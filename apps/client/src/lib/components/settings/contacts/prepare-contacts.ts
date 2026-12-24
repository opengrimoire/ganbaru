import { getContacts } from "$lib/stores/contacts.svelte";
import { getInvitationCodes } from "$lib/stores/invitation-codes.svelte";
import { getInvitationServer } from "$lib/stores/invitation-server.svelte";

/**
 * Reads what the Contacts page lists beside the inbox. Each part reports its own failure where it shows, so this
 * resolves either way. Codes and the invitation server need a computer, so a phone reads only its contacts.
 */
export async function prepareContacts(): Promise<void> {
  const contacts = getContacts();
  const reads: Promise<unknown>[] = [contacts.ensureLoaded()];
  if (__GANBARU_BUILD_PLATFORM__ !== "android") reads.push(getInvitationCodes().startWaiting(), getInvitationServer().refresh());
  await Promise.allSettled(reads);
}
