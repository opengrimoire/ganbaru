import { untrack } from "svelte";
import { loadScopeAccess, normalizeCollaborationError, onCollaborationChanged, type ScopeRef } from "$lib/api/collaboration";
import { beginAccessRead, IDLE_ACCESS_READ, settleAccessRead, type AccessRead } from "$lib/components/sharing/access-read";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * The access read of each channel whose composer is open, so the main and thread composers of a channel share one
 * read. A read stays in place across reloads, and a sharing change reloads every channel read.
 */
let reads = $state<Record<string, AccessRead>>({});
let nextToken = 0;
let generation = 0;
let listening = false;

onActiveVaultIdentityChange(() => {
  generation += 1;
  reads = {};
});

function channelScope(channelId: string): ScopeRef {
  return { kind: "chat_channel", rootKey: channelId };
}

function load(channelId: string): void {
  const scope = channelScope(channelId);
  const token = ++nextToken;
  const expected = generation;
  reads[channelId] = beginAccessRead(reads[channelId] ?? IDLE_ACCESS_READ, scope, token);
  loadScopeAccess(scope).then(
    (access) => {
      if (expected !== generation) return;
      reads[channelId] = settleAccessRead(reads[channelId] ?? IDLE_ACCESS_READ, scope, token, { ok: true, access });
    },
    (error: unknown) => {
      if (expected !== generation) return;
      const code = normalizeCollaborationError(error).code;
      reads[channelId] = settleAccessRead(reads[channelId] ?? IDLE_ACCESS_READ, scope, token, { ok: false, code });
    },
  );
}

function startListening(): void {
  if (listening) return;
  listening = true;
  onCollaborationChanged(() => {
    for (const channelId of Object.keys(reads)) load(channelId);
  }).catch((error: unknown) => {
    listening = false;
    console.error("Listen for channel access changes failed", error);
  });
}

/** Channel access state: the access read per channel and the actions that start or retry one. */
export function getChannelAccess() {
  return {
    /** The read of `channelId`'s access; idle until a surface calls `ensure` for it. */
    read(channelId: string): AccessRead {
      return reads[channelId] ?? IDLE_ACCESS_READ;
    },
    /**
     * Starts the read of `channelId`'s access unless one already exists. Call it from an effect, not while rendering.
     * The calling effect tracks only `channelId`, so a failed read settling does not rerun it into an endless retry.
     */
    ensure(channelId: string): void {
      untrack(() => {
        startListening();
        if (reads[channelId] === undefined) load(channelId);
      });
    },
    /** Reads `channelId`'s access again, keeping the last answer or failure on screen meanwhile. */
    reload(channelId: string): void {
      untrack(() => {
        startListening();
        load(channelId);
      });
    },
  };
}
