import { loadPersonMailbox, loadVaultRelay } from "$lib/api/collaboration";
import { getSyncCompanionHost } from "$lib/api/sync";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";
import type { MailboxSetupRead, VaultServerOffer } from "./mailbox-setup";

/**
 * Reads what the invitation server setup shows and keeps the latest answer for the active vault, so it opens with it
 * already in place and only checks it again in the background.
 */

let latest: MailboxSetupRead | null = null;
/** Orders the reads: only the newest one that finished in the active vault is kept. */
let started = 0;
let kept = 0;

onActiveVaultIdentityChange(() => {
  latest = null;
  kept = started;
});

/** The latest answer in the active vault, or null before the first one. */
export function latestMailboxRead(): MailboxSetupRead | null {
  return latest;
}

/**
 * The server of the vault this desktop can use. A failed read only hides that option, since the code field still
 * creates a mailbox.
 */
async function readVaultServer(): Promise<VaultServerOffer | null> {
  try {
    const relay = await loadVaultRelay();
    if (relay !== null) return { state: "ready", address: relay.relayAddress };
    const host = await getSyncCompanionHost();
    return host === null ? null : { state: "off", host };
  } catch (cause: unknown) {
    console.warn("the vault's server could not be read", cause);
    return null;
  }
}

/** Reads the mailbox and the vault server that could hold it, or that could also deliver shared items. */
export async function readMailboxSetup(): Promise<MailboxSetupRead> {
  const number = ++started;
  const [mailbox, vaultServer] = await Promise.all([loadPersonMailbox(), readVaultServer()]);
  const read: MailboxSetupRead = { mailbox, vaultServer };
  if (number > kept) {
    kept = number;
    latest = read;
  }
  return read;
}
