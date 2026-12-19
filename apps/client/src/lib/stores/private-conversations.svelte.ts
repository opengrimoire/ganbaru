import { untrack } from "svelte";
import {
  listPrivateConversations,
  normalizeCollaborationError,
  onCollaborationChanged,
  type CollaborationErrorCode,
  type PrivateConversations,
} from "$lib/api/collaboration";
import { listenSyncApplied } from "$lib/api/sync";
import { CHAT_SYNC_TABLES } from "$lib/chat/sync-presentation";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/** The read of one project's private channels and direct conversations; a reload keeps the last answer on screen. */
export type PrivateConversationsRead =
  | { phase: "idle" }
  | { phase: "loading"; token: number; previous: PrivateConversations | null }
  | { phase: "loaded"; view: PrivateConversations }
  | { phase: "failed"; code: CollaborationErrorCode };

const IDLE: PrivateConversationsRead = { phase: "idle" };

/**
 * One read per project, shared by the Chat sidebar sections and the header switcher, so a project's private
 * conversations are listed once however many surfaces show them.
 */
let reads = $state<Record<string, PrivateConversationsRead>>({});
let nextToken = 0;
let generation = 0;
let listening = false;

onActiveVaultIdentityChange(() => {
  generation += 1;
  reads = {};
});

function load(projectId: string): void {
  const token = ++nextToken;
  const expected = generation;
  const current = reads[projectId] ?? IDLE;
  const previous = current.phase === "loaded" ? current.view : current.phase === "loading" ? current.previous : null;
  reads[projectId] = { phase: "loading", token, previous };
  const settle = (next: PrivateConversationsRead): void => {
    if (expected !== generation) return;
    const latest = reads[projectId];
    if (latest?.phase === "loading" && latest.token === token) reads[projectId] = next;
  };
  listPrivateConversations(projectId).then(
    (view) => settle({ phase: "loaded", view }),
    (error: unknown) => settle({ phase: "failed", code: normalizeCollaborationError(error).code }),
  );
}

function reloadAll(): void {
  for (const projectId of Object.keys(reads)) load(projectId);
}

function startListening(): void {
  if (listening) return;
  listening = true;
  onCollaborationChanged(reloadAll).catch((error: unknown) => {
    listening = false;
    console.error("Listen for private conversation changes failed", error);
  });
  listenSyncApplied((tables) => {
    if (tables.some((table) => CHAT_SYNC_TABLES.includes(table))) reloadAll();
  }).catch((error: unknown) => console.error("Listen for synced private conversations failed", error));
}

/** The view a read shows: its answer, or the last answer while a reload runs. */
export function privateConversationsView(read: PrivateConversationsRead): PrivateConversations | null {
  if (read.phase === "loaded") return read.view;
  return read.phase === "loading" ? read.previous : null;
}

/** Private conversations state: the read per project and the actions that start or repeat one. */
export function getPrivateConversations() {
  return {
    /** The read of `projectId`'s private conversations; idle until a surface asks for it. */
    read(projectId: string): PrivateConversationsRead {
      return reads[projectId] ?? IDLE;
    },
    /** Starts the read of `projectId` unless one exists. Call it from an effect, not while rendering. */
    ensure(projectId: string): void {
      untrack(() => {
        startListening();
        if (reads[projectId] === undefined) load(projectId);
      });
    },
    /** Reads `projectId` again, keeping its last answer on screen meanwhile. */
    reload(projectId: string): void {
      untrack(() => {
        startListening();
        load(projectId);
      });
    },
  };
}
