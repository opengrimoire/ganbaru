import { loadScopeAccess, normalizeCollaborationError, onCollaborationChanged, type ScopeRef } from "$lib/api/collaboration";
import { beginAccessRead, IDLE_ACCESS_READ, settleAccessRead, type AccessRead } from "$lib/components/sharing/access-read";
import { assigneePeople, personLabel, type OwnPerson } from "$lib/projects/assignees";
import type { PersonLabelLookup } from "$lib/projects/display";
import { getContacts } from "./contacts.svelte";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * The access read of each project whose people a task surface shows, so every assignee picker and list cell of a
 * project shares one read. A read stays in place across reloads, and a sharing change reloads every project read.
 */
let reads = $state<Record<string, AccessRead>>({});
let nextToken = 0;
let generation = 0;
let listening = false;

onActiveVaultIdentityChange(() => {
  generation += 1;
  reads = {};
});

function projectScope(projectId: string): ScopeRef {
  return { kind: "project", rootKey: projectId };
}

/** Reads project `projectId`'s access; resolves whether the read landed an answer, for a retry's feedback. */
function load(projectId: string): Promise<boolean> {
  const scope = projectScope(projectId);
  const token = ++nextToken;
  const expected = generation;
  reads[projectId] = beginAccessRead(reads[projectId] ?? IDLE_ACCESS_READ, scope, token);
  return loadScopeAccess(scope).then(
    (access) => {
      if (expected !== generation) return false;
      const current = reads[projectId] ?? IDLE_ACCESS_READ;
      const next = settleAccessRead(current, scope, token, { ok: true, access });
      reads[projectId] = next;
      return next.phase === "loaded";
    },
    (error: unknown) => {
      if (expected !== generation) return false;
      const current = reads[projectId] ?? IDLE_ACCESS_READ;
      reads[projectId] = settleAccessRead(current, scope, token, { ok: false, code: normalizeCollaborationError(error).code });
      return false;
    },
  );
}

function startListening(): void {
  if (listening) return;
  listening = true;
  onCollaborationChanged(() => {
    for (const projectId of Object.keys(reads)) void load(projectId);
  }).catch((error: unknown) => {
    listening = false;
    console.error("Listen for project access changes failed", error);
  });
}

/**
 * The viewer's own person from the local identity: null when none exists, and undefined until the contacts read
 * answers, or when it failed, which then reads as no identity.
 */
function ownPerson(): OwnPerson | null | undefined {
  const contacts = getContacts();
  const identity = contacts.identity;
  if (identity !== null) return { personId: identity.contactId, personKey: identity.publicKey };
  return contacts.loaded || contacts.error !== null ? null : undefined;
}

/** Project people state: the access read per project and the actions that start or retry one. */
export function getProjectPeople() {
  return {
    ownPerson,
    /** The read of `projectId`'s access; idle until a surface calls `ensure` for it. */
    read(projectId: string): AccessRead {
      return reads[projectId] ?? IDLE_ACCESS_READ;
    },
    /** Starts the read of `projectId`'s access unless one already exists. Call it from an effect, not while rendering. */
    ensure(projectId: string): void {
      startListening();
      void getContacts().ensureLoaded();
      if (reads[projectId] === undefined) void load(projectId);
    },
    /** Names the people project `projectId`'s task history refers to, from its access read, the identity, and contacts. */
    labels(projectId: string): PersonLabelLookup {
      const own = ownPerson();
      const people = assigneePeople(reads[projectId] ?? IDLE_ACCESS_READ, own);
      const sources = {
        ownPersonId: own?.personId ?? null,
        known: people.phase === "ready" ? people.candidates.known : [],
        contacts: getContacts().contacts,
      };
      return (personId) => personLabel(personId, sources);
    },
    /** Reads `projectId`'s access again, keeping the last answer or failure on screen meanwhile. */
    reload(projectId: string): Promise<boolean> {
      startListening();
      return load(projectId);
    },
  };
}
