import { invoke } from "@tauri-apps/api/core";
import { ensureDbUrl } from "$lib/api/db";
import { isPersonId } from "$lib/contacts/person-id";
import { isAgentParticipantId } from "$lib/chat/agents/agent-participant-id";
import { withLocalizedProjectsRefusal } from "$lib/projects/refusals";
import { readArray, readBoolean, readIdentifier, readNonNegativeSafeInteger, readNullable, readRecord, readString } from "$lib/utils/readers";

/**
 * The agents added to a project in Project settings. A project offers only these agents to its task people, person
 * fields, the People cells of its pages, and its Chat channels.
 */

const MAX_HUE = 359;

/** An agent on a project's roster. */
export interface ProjectRosterAgent {
  /** The id tasks and People cells name the agent by; in a shared project, the id it is published under. */
  participantId: string;
  /** The agent's name, or null when this device no longer knows it. */
  name: string | null;
  /** The hue a published agent shows under, or null for an agent of this person. */
  hue: number | null;
  /** The person the agent belongs to, or null when no person identity is known. */
  ownerPersonId: string | null;
  /** This person's own id of the agent when it is one of theirs. */
  localAgentId: string | null;
  /** Whether the project offers the agent now; an archived or unpublished agent stays listed until removed. */
  available: boolean;
  /** Whether this person may remove the agent from the project. */
  removable: boolean;
  addedAt: string;
}

function readAgentId(value: unknown, label: string): string {
  if (isAgentParticipantId(value)) return value;
  throw new Error(`${label} must be an agent id`);
}

function readPersonId(value: unknown, label: string): string {
  if (isPersonId(value)) return value;
  throw new Error(`${label} must be a person id`);
}

function readHue(value: unknown, label: string): number {
  const hue = readNonNegativeSafeInteger(value, label);
  if (hue > MAX_HUE) throw new Error(`${label} must be a hue`);
  return hue;
}

/**
 * Reads one roster agent of a native answer.
 *
 * @throws {Error} When the row does not have the shape of a roster agent.
 */
export function readProjectRosterAgent(value: unknown, label: string): ProjectRosterAgent {
  const record = readRecord(value, label);
  return {
    participantId: readAgentId(record.participantId, `${label}.participantId`),
    name: readNullable(record.name, `${label}.name`, readIdentifier),
    hue: readNullable(record.hue, `${label}.hue`, readHue),
    ownerPersonId: readNullable(record.ownerPersonId, `${label}.ownerPersonId`, readPersonId),
    localAgentId: readNullable(record.localAgentId, `${label}.localAgentId`, readAgentId),
    available: readBoolean(record.available, `${label}.available`),
    removable: readBoolean(record.removable, `${label}.removable`),
    addedAt: readString(record.addedAt, `${label}.addedAt`),
  };
}

function readRoster(value: unknown, command: string): ProjectRosterAgent[] {
  return readArray(value, command, readProjectRosterAgent);
}

/**
 * The agents on project `projectId`'s roster, by name.
 *
 * @throws {Error} When the native answer is not a roster.
 */
export async function loadProjectAgents(projectId: string): Promise<ProjectRosterAgent[]> {
  const dbUrl = await ensureDbUrl();
  return readRoster(await invoke<unknown>("projects_agents", { dbUrl, projectId }), "projects_agents");
}

/**
 * Adds one of this person's agents, by its own participant id, to a project and answers the new roster. In a shared
 * project the agent must be published into the project's space first.
 */
export async function addProjectAgent(projectId: string, agentId: string): Promise<ProjectRosterAgent[]> {
  const dbUrl = await ensureDbUrl();
  const rows = await withLocalizedProjectsRefusal(() =>
    invoke<unknown>("projects_add_agent", { dbUrl, request: { projectId, agentId } }),
  );
  return readRoster(rows, "projects_add_agent");
}

/** How many of a project's Chat channels removing the agent takes it out of. */
export async function previewProjectAgentRemoval(projectId: string, agentId: string): Promise<number> {
  const dbUrl = await ensureDbUrl();
  const answer = await invoke<unknown>("projects_agent_removal_preview", { dbUrl, request: { projectId, agentId } });
  const record = readRecord(answer, "projects_agent_removal_preview");
  return readNonNegativeSafeInteger(record.channelCount, "projects_agent_removal_preview.channelCount");
}

/** Removes an agent from a project and from the project's Chat channels, and answers the new roster. */
export async function removeProjectAgent(projectId: string, agentId: string): Promise<ProjectRosterAgent[]> {
  const dbUrl = await ensureDbUrl();
  const rows = await withLocalizedProjectsRefusal(() =>
    invoke<unknown>("projects_remove_agent", { dbUrl, request: { projectId, agentId } }),
  );
  return readRoster(rows, "projects_remove_agent");
}
