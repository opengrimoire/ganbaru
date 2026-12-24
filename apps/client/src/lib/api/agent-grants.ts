import { readArray, readBoolean, readEnum, readIdentifier, readNonNegativeSafeInteger, readNullable, readRecord, readString } from "$lib/utils/readers";
import { isPersonId } from "$lib/contacts/person-id";
import { MEMBER_STATUSES, invokeCollaboration, invokeCollaborationChange, type MemberStatus, type ScopeRef } from "./collaboration";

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

/** Revokes the grant of one person (by person key, or by the person id a listed grant names) or everyone; work already granted is not started again. */
export function revokeAgentGrant(spaceId: string, agentId: string, grantee: string): Promise<void> {
  return invokeCollaborationChange("collaboration_revoke_agent_grant", () => undefined, {
    request: { spaceId, agentId, grantee },
  });
}

/** Where a grant editor reads agent access: a Chat channel or a shared scope root. */
export type AgentAccessPlace = { kind: "channel"; channelId: string } | { kind: "scope"; scope: ScopeRef };

/** Where a channel or scope lives, as agent access sees it. */
export const AGENT_ACCESS_HOMES = ["personal", "pending", "shared"] as const;
export type AgentAccessHome = (typeof AGENT_ACCESS_HOMES)[number];

/** One person the space lists, as a grant editor names them. */
export interface AgentAccessMember {
  /** The person key a grant request names. */
  personKey: string;
  /** The person id a listed grant names. */
  personId: string;
  name: string | null;
  hue: number;
  status: MemberStatus;
  isSelf: boolean;
}

/** Agent access of one channel or scope: where it lives, this person's published agents, and who a grant may name. */
export interface AgentAccess {
  home: AgentAccessHome;
  /** The shared space, for a shared home. */
  spaceId: string | null;
  /** The name of the item the space shares, null when this vault holds none. */
  spaceTitle: string | null;
  /** Whether this person holds active access there, which publishing and granting need. */
  canManage: boolean;
  published: PublishedAgent[];
  members: AgentAccessMember[];
}

/** Most people one access read lists: every member of the largest space. */
const MAX_ACCESS_MEMBERS = 257;

function readAccessMember(value: unknown, label: string): AgentAccessMember {
  const record = readRecord(value, label);
  if (!isPersonId(record.personId)) throw new Error(`${label}.personId must be a person id`);
  return {
    personKey: readString(record.personKey, `${label}.personKey`),
    personId: record.personId,
    name: readNullable(record.name, `${label}.name`, readString),
    hue: readHue(record.hue, `${label}.hue`),
    status: readEnum(record.status, MEMBER_STATUSES, `${label}.status`),
    isSelf: readBoolean(record.isSelf, `${label}.isSelf`),
  };
}

/** Reads agent access, refusing a shared home without its space and a personal or pending home that lists anything. */
export function parseAgentAccess(value: unknown): AgentAccess {
  const record = readRecord(value, "agent access");
  const home = readEnum(record.home, AGENT_ACCESS_HOMES, "agent access.home");
  const spaceId = readNullable(record.spaceId, "agent access.spaceId", readIdentifier);
  const spaceTitle = readNullable(record.spaceTitle, "agent access.spaceTitle", readString);
  const published = parsePublishedAgents(record.published);
  const members = readArray(record.members, "agent access.members", readAccessMember);
  if (members.length > MAX_ACCESS_MEMBERS) throw new Error("agent access.members lists too many people");
  const canManage = readBoolean(record.canManage, "agent access.canManage");
  const consistent = home === "shared"
    ? spaceId !== null
    : spaceId === null && spaceTitle === null && !canManage && published.length === 0 && members.length === 0;
  if (!consistent) throw new Error("agent access does not match its home");
  return { home, spaceId, spaceTitle, canManage, published, members };
}

/** Reads agent access for a channel or a scope. */
export function loadAgentAccess(place: AgentAccessPlace): Promise<AgentAccess> {
  const request = place.kind === "channel" ? { channelId: place.channelId } : { scope: { ...place.scope } };
  return invokeCollaboration("collaboration_agent_access", parseAgentAccess, { request });
}
