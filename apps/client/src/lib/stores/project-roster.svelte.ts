import { untrack } from "svelte";
import { loadProjectAgents, type ProjectRosterAgent } from "$lib/api/project-agents";

/**
 * The agents added to each project, read on demand, so the surfaces that offer agents, such as a project's Chat
 * channel pickers, offer only the agents on the project's roster. A surface that changes a roster lands the new one
 * here.
 */

/** The read of one project's roster; a reload keeps the last roster meanwhile. */
export type ProjectRosterRead =
  | { phase: "idle" }
  | { phase: "loading"; token: number; previous: ProjectRosterAgent[] | null }
  | { phase: "loaded"; roster: ProjectRosterAgent[] }
  | { phase: "failed" };

const IDLE: ProjectRosterRead = { phase: "idle" };
const reads = $state<Record<string, ProjectRosterRead>>({});
let nextToken = 0;

async function load(projectId: string): Promise<void> {
  const token = ++nextToken;
  const current = reads[projectId];
  const previous = current?.phase === "loaded" ? current.roster : current?.phase === "loading" ? current.previous : null;
  reads[projectId] = { phase: "loading", token, previous };
  try {
    const roster = await loadProjectAgents(projectId);
    const latest = reads[projectId];
    if (latest?.phase !== "loading" || latest.token !== token) return;
    reads[projectId] = { phase: "loaded", roster };
  } catch (error: unknown) {
    console.error("Read a project's agents failed", error);
    const latest = reads[projectId];
    if (latest?.phase !== "loading" || latest.token !== token) return;
    reads[projectId] = { phase: "failed" };
  }
}

/**
 * The ids an agent on `roster` may be offered under: its roster id, and this person's own id of it, which Chat
 * channels name their own agents by.
 */
export function rosterAgentIds(roster: readonly ProjectRosterAgent[]): Set<string> {
  const ids = new Set<string>();
  for (const agent of roster) {
    if (!agent.available) continue;
    ids.add(agent.participantId);
    if (agent.localAgentId !== null) ids.add(agent.localAgentId);
  }
  return ids;
}

/** Project roster state: the read per project and the actions that start, retry, or land it. */
export function getProjectRoster() {
  return {
    read(projectId: string): ProjectRosterRead {
      return reads[projectId] ?? IDLE;
    },
    /** The ids of the agents `projectId` offers, or null until its roster is read. */
    offeredIds(projectId: string): Set<string> | null {
      const read = reads[projectId] ?? IDLE;
      const roster = read.phase === "loaded" ? read.roster : read.phase === "loading" ? read.previous : null;
      return roster === null ? null : rosterAgentIds(roster);
    },
    /** Reads `projectId`'s roster again; call it from an effect or when a picker opens, since rosters change elsewhere. */
    refresh(projectId: string): void {
      untrack(() => void load(projectId));
    },
    /** Lands a roster a change answered with. */
    land(projectId: string, roster: ProjectRosterAgent[]): void {
      reads[projectId] = { phase: "loaded", roster };
    },
  };
}
