import { getInvitationCodes } from "$lib/stores/invitation-codes.svelte";
import { latestMailboxRead, readMailboxSetup } from "./mailbox-read";

/** How long the invitations tab may wait for what it lists before it shows with loaders in the missing places. */
const PREPARE_LIMIT_MS = 500;

let mailboxRead: Promise<void> | null = null;

/** Reads the mailbox once at a time while there is no answer; the setup itself reports a failure. */
function prepareMailbox(): Promise<void> {
  if (latestMailboxRead() !== null) return Promise.resolve();
  mailboxRead ??= readMailboxSetup()
    .then(() => undefined, (cause: unknown) => console.warn("person mailbox could not be read ahead", cause))
    .finally(() => { mailboxRead = null; });
  return mailboxRead;
}

/**
 * Reads what the invitations tab lists beside the inbox; resolves once it is there or the wait reached its limit. Codes
 * and the mailbox need a computer, so a phone has nothing to read ahead.
 */
export async function prepareInvitationsTab(): Promise<void> {
  if (__GANBARU_BUILD_PLATFORM__ === "android") return;
  let limit: ReturnType<typeof setTimeout> | undefined;
  const reached = new Promise<void>((resolve) => { limit = setTimeout(resolve, PREPARE_LIMIT_MS); });
  await Promise.race([Promise.all([prepareMailbox(), getInvitationCodes().startWaiting()]), reached]);
  clearTimeout(limit);
}
