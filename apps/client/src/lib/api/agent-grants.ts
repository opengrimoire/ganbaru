import { readArray, readEnum, readIdentifier, readNonNegativeSafeInteger, readRecord, readString } from "$lib/utils/readers";
import { isPersonId } from "$lib/contacts/person-id";
import { invokeCollaboration, invokeCollaborationChange } from "./collaboration";

/**
 * Published agents and agent grants of shared spaces. A person publishes their own agents into a space so other members
 * can mention them, and grants one member or everyone work from an agent up to a ceiling. Own is never grantable.
 */

/** The most access a grant gives, narrowest first. */
export const AGENT_GRANT_CEILINGS = ["talk", "read", "ask"] as const;
export type AgentGrantCeiling = (typeof AGENT_GRANT_CEILINGS)[number];

/** The grantee of a grant to every member of the space. */
export const AGENT_GRANTEE_EVERYONE = "everyone";

/** The most agents one person publishes into one space. */
export const MAX_PUBLISHED_AGENTS_PER_PERSON = 8;

const MAX_HUE = 359;
const MAX_LISTED_GRANTS = 257;

/** A live grant of a published agent. */
export interface AgentGrant {
  /** A member's person id, or `everyone`. */
  grantee: string;
  ceiling: AgentGrantCeiling;
}

/** One of this person's agents published into a space. */
export interface PublishedAgent {
  /** The local agent's participant id. */
  agentId: string;
  /** The id the other members see and mention. */
  publishedId: string;
  name: string;
  hue: number;
  providerLabel: string;
  grants: AgentGrant[];
}

/** What to publish: the local agent and how the other members see it. */
export interface PublishAgentInput {
  spaceId: string;
  agentId: string;
  name: string;
  hue: number;
  providerLabel: string;
}

function readGrantee(value: unknown, label: string): string {
  if (value === AGENT_GRANTEE_EVERYONE || isPersonId(value)) return value;
  throw new Error(`${label} must be a person id or everyone`);
}

function readGrant(value: unknown, label: string): AgentGrant {
  const record = readRecord(value, label);
  return {
    grantee: readGrantee(record.grantee, `${label}.grantee`),
    ceiling: readEnum(record.ceiling, AGENT_GRANT_CEILINGS, `${label}.ceiling`),
  };
}

function readHue(value: unknown, label: string): number {
  const hue = readNonNegativeSafeInteger(value, label);
  if (hue > MAX_HUE) throw new Error(`${label} must be a hue below 360`);
  return hue;
}

function readPublishedAgent(value: unknown, label: string): PublishedAgent {
  const record = readRecord(value, label);
  const publishedId = readString(record.publishedId, `${label}.publishedId`);
  if (!publishedId.startsWith("agent-of:")) throw new Error(`${label}.publishedId must be a published agent id`);
  const grants = readArray(record.grants, `${label}.grants`, readGrant);
  if (grants.length > MAX_LISTED_GRANTS) throw new Error(`${label}.grants holds too many grants`);
  return {
    agentId: readIdentifier(record.agentId, `${label}.agentId`),
    publishedId,
    name: readString(record.name, `${label}.name`),
    hue: readHue(record.hue, `${label}.hue`),
    providerLabel: readString(record.providerLabel, `${label}.providerLabel`),
    grants,
  };
}

/** Reads one published agent. */
export function parsePublishedAgent(value: unknown): PublishedAgent {
  return readPublishedAgent(value, "published agent");
}

/** Reads this person's published agents of a space. */
export function parsePublishedAgents(value: unknown): PublishedAgent[] {
  const agents = readArray(value, "published agents", readPublishedAgent);
  if (agents.length > MAX_PUBLISHED_AGENTS_PER_PERSON) throw new Error("published agents holds too many agents");
  return agents;
}

/** This person's agents published into the space, with their live grants. */
export function listPublishedAgents(spaceId: string): Promise<PublishedAgent[]> {
  return invokeCollaboration("collaboration_agent_grants", parsePublishedAgents, { request: { spaceId } });
}

/** Publishes one of this person's agents into a shared space, or updates how it shows there. */
export function publishAgent(input: PublishAgentInput): Promise<PublishedAgent> {
  return invokeCollaborationChange("collaboration_publish_agent", parsePublishedAgent, { request: { ...input } });
}

/** Grants one member (by person key) or everyone work from a published agent, up to `ceiling`. */
export function setAgentGrant(spaceId: string, agentId: string, grantee: string, ceiling: AgentGrantCeiling): Promise<void> {
  return invokeCollaborationChange("collaboration_set_agent_grant", () => undefined, {
    request: { spaceId, agentId, grantee, ceiling },
  });
}

/** Revokes the grant of one member (by person key) or everyone; work already granted is not started again. */
export function revokeAgentGrant(spaceId: string, agentId: string, grantee: string): Promise<void> {
  return invokeCollaborationChange("collaboration_revoke_agent_grant", () => undefined, {
    request: { spaceId, agentId, grantee },
  });
}
