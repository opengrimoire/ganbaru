import { untrack } from "svelte";
import { loadScopeAccess, normalizeCollaborationError, onCollaborationChanged, type ScopeRef } from "$lib/api/collaboration";
import { loadProjectTaskAgents } from "$lib/api/projects";
import { beginAccessRead, IDLE_ACCESS_READ, settleAccessRead, type AccessRead } from "$lib/components/sharing/access-read";
import {
  assigneePeople,
  beginAgentsRead,
  IDLE_AGENTS_READ,
  personLabel,
  settleAgentsRead,
  type OwnPersonRead,
  type ProjectAgentsRead,
} from "$lib/projects/assignees";
import type { PersonLabelLookup } from "$lib/projects/display";
import { getContacts } from "./contacts.svelte";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * The access read and the agent read of each project whose people a task surface shows, so every assignee and
 * reviewer picker of a project shares one of each. A read stays in place across reloads, and a sharing change
 * reloads every project read.
 */
let reads = $state<Record<string, AccessRead>>({});
let agentReads = $state<Record<string, ProjectAgentsRead>>({});
let nextToken = 0;
let generation = 0;
let listening = false;

onActiveVaultIdentityChange(() => {
  generation += 1;
  reads = {};
  agentReads = {};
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

/** Reads the agents project `projectId`'s tasks can name; resolves whether the read landed an answer. */
function loadAgents(projectId: string): Promise<boolean> {
  const token = ++nextToken;
  const expected = generation;
  agentReads[projectId] = beginAgentsRead(agentReads[projectId] ?? IDLE_AGENTS_READ, token);
  return loadProjectTaskAgents(projectId).then(
    (agents) => {
      if (expected !== generation) return false;
      const next = settleAgentsRead(agentReads[projectId] ?? IDLE_AGENTS_READ, token, { phase: "loaded", agents });
      agentReads[projectId] = next;
      return next.phase === "loaded";
    },
    (error: unknown) => {
      if (expected !== generation) return false;
      console.error("Read the agents of a project failed", error);
      agentReads[projectId] = settleAgentsRead(agentReads[projectId] ?? IDLE_AGENTS_READ, token, { phase: "failed" });
      return false;
    },
  );
}

function startListening(): void {
  if (listening) return;
  listening = true;
  onCollaborationChanged(() => {
    for (const projectId of Object.keys(reads)) void load(projectId);
    for (const projectId of Object.keys(agentReads)) void loadAgents(projectId);
  }).catch((error: unknown) => {
    listening = false;
    console.error("Listen for project access changes failed", error);
  });
}

/** The viewer's own person from the local identity, as far as the contacts read has answered. */
function ownPerson(): OwnPersonRead {
  const contacts = getContacts();
  const identity = contacts.identity;
  if (identity !== null) return { phase: "ready", person: { personId: identity.contactId, personKey: identity.publicKey } };
  if (contacts.loaded) return { phase: "ready", person: null };
  return contacts.error !== null ? { phase: "failed" } : { phase: "loading" };
}

/** Reads the contacts again when their first read failed, so a retry of a surface that waits on the identity can land. */
async function reloadOwnPerson(): Promise<boolean> {
  if (ownPerson().phase !== "failed") return true;
  await getContacts().refresh();
  return ownPerson().phase === "ready";
}

/**
 * Starts the read of `projectId`'s access unless one already exists. Call it from an effect, not while rendering. The
 * calling effect tracks only `projectId`, so a failed read settling does not rerun it into an endless retry.
 */
function ensureAccess(projectId: string): void {
  untrack(() => {
    startListening();
    void getContacts().ensureLoaded();
    if (reads[projectId] === undefined) void load(projectId);
  });
}

/** Project people state: the access and agent reads per project and the actions that start or retry them. */
export function getProjectPeople() {
  return {
    ownPerson,
    /** The read of `projectId`'s access; idle until a surface calls `ensure` for it. */
    read(projectId: string): AccessRead {
      return reads[projectId] ?? IDLE_ACCESS_READ;
    },
    /** The read of the agents `projectId`'s tasks can name; idle until a surface calls `ensureAgents` for it. */
    agents(projectId: string): ProjectAgentsRead {
      return agentReads[projectId] ?? IDLE_AGENTS_READ;
    },
    /**
     * Starts the read of `projectId`'s access unless one already exists. Call it from an effect, not while rendering. The
     * calling effect tracks only `projectId`, so a failed read settling does not rerun it into an endless retry.
     */
    ensure: ensureAccess,
    /** Starts the access read as `ensure` does, and the agent read of `projectId` unless one already exists. */
    ensureAgents(projectId: string): void {
      ensureAccess(projectId);
      untrack(() => {
        if (agentReads[projectId] === undefined) void loadAgents(projectId);
      });
    },
    /** Reads the agents of `projectId` again, as a picker does when it opens, since Chat agents change elsewhere. */
    refreshAgents(projectId: string): void {
      untrack(() => void loadAgents(projectId));
    },
    /**
     * Names the people and agents project `projectId`'s task history refers to, from its access read, the identity,
     * contacts, and its agent read.
     */
    labels(projectId: string): PersonLabelLookup {
      const own = ownPerson();
      const people = assigneePeople(reads[projectId] ?? IDLE_ACCESS_READ, own);
      const agents = agentReads[projectId] ?? IDLE_AGENTS_READ;
      const settled = agents.phase === "loading" ? agents.previous : agents.phase === "idle" ? null : agents;
      const sources = {
        ownPersonId: own.phase === "ready" ? (own.person?.personId ?? null) : null,
        known: people.phase === "ready" ? people.candidates.known : [],
        contacts: getContacts().contacts,
        agents: settled?.phase === "loaded" ? settled.agents : [],
      };
      return (personId) => personLabel(personId, sources);
    },
    /**
     * Reads `projectId`'s access again, keeping the last answer or failure on screen meanwhile, its agents when a surface
     * reads them, and the contacts too when their read failed.
     */
    async reload(projectId: string): Promise<boolean> {
      startListening();
      const agents = agentReads[projectId] === undefined ? Promise.resolve(true) : loadAgents(projectId);
      const [access, own, agentsLanded] = await Promise.all([load(projectId), reloadOwnPerson(), agents]);
      return access && own && agentsLanded;
    },
  };
}
