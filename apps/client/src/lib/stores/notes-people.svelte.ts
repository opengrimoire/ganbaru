import { untrack } from "svelte";
import { loadScopeAccess, normalizeCollaborationError, onCollaborationChanged, type ScopeRef } from "$lib/api/collaboration";
import { loadNotesPeopleCandidates, type NotesPeopleCandidates } from "$lib/api/notes/people";
import { beginAccessRead, IDLE_ACCESS_READ, settleAccessRead, type AccessRead } from "$lib/components/sharing/access-read";
import { rememberNotesPeopleLabels } from "$lib/notes/database/people-names.svelte";
import { assigneePeople, ownPeople, type AssigneePeople, type ProjectAgentsRead } from "$lib/projects/assignees";
import { getContacts } from "./contacts.svelte";
import { getProjectPeople } from "./project-people.svelte";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/** A settled read of who a data source's People properties can name. */
type CandidatesSettled = { phase: "loaded"; candidates: NotesPeopleCandidates } | { phase: "failed" };

/** The candidates read of one data source; a reload keeps the last settled answer on screen. */
type CandidatesRead = { phase: "idle" } | { phase: "loading"; token: number; previous: CandidatesSettled | null } | CandidatesSettled;

const IDLE_CANDIDATES_READ: CandidatesRead = { phase: "idle" };

/**
 * The candidates read of each data source whose People values a view shows, and the access read of each shared space
 * those live in, so every People cell of a database shares one of each. A sharing change reloads them all.
 */
let candidateReads = $state<Record<string, CandidatesRead>>({});
let accessReads = $state<Record<string, AccessRead>>({});
let nextToken = 0;
let generation = 0;
let listening = false;

onActiveVaultIdentityChange(() => {
  generation += 1;
  candidateReads = {};
  accessReads = {};
});

function scopeKey(scope: ScopeRef): string {
  return `${scope.kind}:${scope.rootKey}`;
}

function settled(read: CandidatesRead): CandidatesSettled | null {
  if (read.phase === "loading") return read.previous;
  return read.phase === "idle" ? null : read;
}

/** Reads the access of shared space `scope`; resolves whether the read landed an answer. */
function loadAccess(scope: ScopeRef): Promise<boolean> {
  const key = scopeKey(scope);
  const token = ++nextToken;
  const expected = generation;
  accessReads[key] = beginAccessRead(accessReads[key] ?? IDLE_ACCESS_READ, scope, token);
  return loadScopeAccess(scope).then(
    (access) => {
      if (expected !== generation) return false;
      const next = settleAccessRead(accessReads[key] ?? IDLE_ACCESS_READ, scope, token, { ok: true, access });
      accessReads[key] = next;
      return next.phase === "loaded";
    },
    (error: unknown) => {
      if (expected !== generation) return false;
      const code = normalizeCollaborationError(error).code;
      accessReads[key] = settleAccessRead(accessReads[key] ?? IDLE_ACCESS_READ, scope, token, { ok: false, code });
      return false;
    },
  );
}

/**
 * Reads who data source `dataSourceId` can name, records the labels it returns, and starts the access read of its
 * shared space unless one exists; resolves whether the read landed an answer.
 */
function loadCandidates(dataSourceId: string): Promise<boolean> {
  const token = ++nextToken;
  const expected = generation;
  const current = candidateReads[dataSourceId] ?? IDLE_CANDIDATES_READ;
  candidateReads[dataSourceId] = { phase: "loading", token, previous: settled(current) };
  return loadNotesPeopleCandidates(dataSourceId).then(
    (candidates) => {
      if (expected !== generation) return false;
      const read = candidateReads[dataSourceId];
      if (read?.phase !== "loading" || read.token !== token) return false;
      candidateReads[dataSourceId] = { phase: "loaded", candidates };
      rememberNotesPeopleLabels(candidates.labels);
      if (candidates.scope !== null && accessReads[scopeKey(candidates.scope)] === undefined) void loadAccess(candidates.scope);
      return true;
    },
    (error: unknown) => {
      if (expected !== generation) return false;
      console.error("Read the people a Notes database can name failed", error);
      const read = candidateReads[dataSourceId];
      if (read?.phase === "loading" && read.token === token) candidateReads[dataSourceId] = { phase: "failed" };
      return false;
    },
  );
}

function startListening(): void {
  if (listening) return;
  listening = true;
  onCollaborationChanged(() => {
    for (const dataSourceId of Object.keys(candidateReads)) void loadCandidates(dataSourceId);
    for (const read of Object.values(accessReads)) if (read.phase !== "idle") void loadAccess(read.scope);
  }).catch((error: unknown) => {
    listening = false;
    console.error("Listen for Notes access changes failed", error);
  });
}

/** What the People cells of data source `dataSourceId` offer, from its candidates read and its space's access read. */
function people(dataSourceId: string): AssigneePeople {
  const candidates = settled(candidateReads[dataSourceId] ?? IDLE_CANDIDATES_READ);
  if (candidates === null) return { phase: "loading" };
  if (candidates.phase === "failed") return { phase: "failed", failure: { source: "agents" } };
  const { scope, agents } = candidates.candidates;
  const agentsRead: ProjectAgentsRead = { phase: "loaded", agents };
  const own = getProjectPeople().ownPerson();
  if (scope === null) return ownPeople(own, agentsRead);
  return assigneePeople(accessReads[scopeKey(scope)] ?? IDLE_ACCESS_READ, own, agentsRead, "edit_notes");
}

/** Notes People state: one candidates read per data source and the actions that start or retry it. */
export function getNotesPeople() {
  return {
    people,
    /**
     * Starts the candidates read of `dataSourceId` unless one exists, which also names the people its values refer to.
     * Call it from an effect; the effect tracks only `dataSourceId`, so a failed read settling does not rerun it.
     */
    ensure(dataSourceId: string): void {
      untrack(() => {
        startListening();
        void getContacts().ensureLoaded();
        if (candidateReads[dataSourceId] === undefined) void loadCandidates(dataSourceId);
      });
    },
    /** Reads the candidates of `dataSourceId` again, as a picker does when it opens and after a change lands. */
    refresh(dataSourceId: string): void {
      untrack(() => void loadCandidates(dataSourceId));
    },
    /** Reads the candidates, the space's access, and a failed identity read again; resolves whether all landed. */
    async reload(dataSourceId: string): Promise<boolean> {
      startListening();
      const contacts = getContacts();
      const identity = getProjectPeople().ownPerson().phase === "failed" ? contacts.refresh().then(() => true) : Promise.resolve(true);
      const candidates = await loadCandidates(dataSourceId);
      const read = candidateReads[dataSourceId];
      const scope = read?.phase === "loaded" ? read.candidates.scope : null;
      const [access] = await Promise.all([scope === null ? Promise.resolve(true) : loadAccess(scope), identity]);
      return candidates && access;
    },
  };
}
