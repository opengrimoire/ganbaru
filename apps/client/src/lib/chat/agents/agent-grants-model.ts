import {
  AGENT_GRANTEE_EVERYONE,
  MAX_PUBLISHED_AGENTS_PER_PERSON,
  type AgentAccess,
  type AgentAccessMember,
  type AgentGrantCeiling,
} from "$lib/api/agent-grants";
import type { MemberStatus } from "$lib/api/collaboration";

/**
 * What a grant editor shows for one channel or scope: why nothing can be granted there, or each of this person's
 * agents with who may ask it for work, and who else a grant could name.
 */

/** A local agent that could be published: its participant id, the name it shows, and its provider label. */
export interface LocalAgentChoice {
  agentId: string;
  name: string;
  providerLabel: string;
  /** Whether the provider account on this device works only for this person. */
  ownerOnly: boolean;
}

/** Why the editor offers no grants. */
export type AgentGrantsBlock = "personal" | "pending" | "notMember";

/** One live grant as the editor lists it. */
export interface AgentGrantEntry {
  /** The person id the grant names, or `everyone`; the key rows are tracked by. */
  key: string;
  /** What a set or revoke request names: the member's person key, or the listed id when the space no longer lists them. */
  requestGrantee: string;
  everyone: boolean;
  name: string | null;
  hue: number;
  /** The grantee's standing, `null` for everyone and `unlisted` when the space no longer lists them. */
  status: MemberStatus | "unlisted" | null;
  ceiling: AgentGrantCeiling;
  /** Whether the ceiling can change; a grant to someone without active access can only be revoked. */
  editable: boolean;
}

/** Someone a new grant can name. */
export interface AgentGrantCandidate {
  /** The person key, or `everyone`. */
  grantee: string;
  everyone: boolean;
  name: string | null;
  hue: number;
}

/** One of this person's agents in the editor. */
export interface AgentGrantsAgent {
  agentId: string;
  name: string;
  providerLabel: string;
  published: boolean;
  /** Whether the provider account works only for this person, which pauses every grant and allows no new one. */
  ownerOnly: boolean;
  grants: AgentGrantEntry[];
  candidates: AgentGrantCandidate[];
}

/** The editor's whole view. */
export type AgentGrantsView =
  | { kind: "blocked"; block: AgentGrantsBlock }
  | { kind: "agents"; spaceId: string; spaceTitle: string | null; agents: AgentGrantsAgent[]; capReached: boolean };

function byName(left: { name: string | null }, right: { name: string | null }): number {
  return (left.name ?? "").localeCompare(right.name ?? "");
}

/** Everyone first, then people the space lists, then grants to people it no longer lists. */
function grantRank(entry: AgentGrantEntry): number {
  if (entry.everyone) return 0;
  return entry.status === "unlisted" ? 2 : 1;
}

function grantEntry(grantee: string, ceiling: AgentGrantCeiling, members: Map<string, AgentAccessMember>): AgentGrantEntry {
  if (grantee === AGENT_GRANTEE_EVERYONE) {
    return { key: grantee, requestGrantee: grantee, everyone: true, name: null, hue: 0, status: null, ceiling, editable: true };
  }
  const member = members.get(grantee);
  if (!member) {
    return { key: grantee, requestGrantee: grantee, everyone: false, name: null, hue: 0, status: "unlisted", ceiling, editable: false };
  }
  return {
    key: grantee,
    requestGrantee: member.personKey,
    everyone: false,
    name: member.name,
    hue: member.hue,
    status: member.status,
    ceiling,
    editable: member.status === "active",
  };
}

function candidatesFor(grants: readonly AgentGrantEntry[], members: readonly AgentAccessMember[]): AgentGrantCandidate[] {
  const granted = new Set(grants.map((grant) => grant.key));
  const people = members
    .filter((member) => !member.isSelf && member.status === "active" && !granted.has(member.personId))
    .map((member) => ({ grantee: member.personKey, everyone: false, name: member.name, hue: member.hue }))
    .sort(byName);
  const everyone: AgentGrantCandidate[] = granted.has(AGENT_GRANTEE_EVERYONE)
    ? []
    : [{ grantee: AGENT_GRANTEE_EVERYONE, everyone: true, name: null, hue: 0 }];
  return [...everyone, ...people];
}

/**
 * Builds the editor's view. Published agents come first with their grants, everyone before people and unlisted people last; local agents not
 * yet published follow, offered only while this person publishes fewer agents than a space holds, since the first
 * grant publishes them.
 *
 * @param access The agent access read of the channel or scope.
 * @param localAgents This device's agents that can be published, which name the published ones too.
 */
export function buildAgentGrantsView(access: AgentAccess, localAgents: readonly LocalAgentChoice[]): AgentGrantsView {
  if (access.home !== "shared" || access.spaceId === null) {
    return { kind: "blocked", block: access.home === "personal" ? "personal" : "pending" };
  }
  if (!access.canManage) return { kind: "blocked", block: "notMember" };
  const members = new Map(access.members.map((member) => [member.personId, member]));
  const local = new Map(localAgents.map((agent) => [agent.agentId, agent]));
  const published = access.published.map((agent): AgentGrantsAgent => {
    const grants = agent.grants
      .map((grant) => grantEntry(grant.grantee, grant.ceiling, members))
      .sort((left, right) => grantRank(left) - grantRank(right) || byName(left, right));
    const choice = local.get(agent.agentId);
    const ownerOnly = choice?.ownerOnly ?? false;
    return {
      agentId: agent.agentId,
      name: choice?.name ?? agent.name,
      providerLabel: choice?.providerLabel ?? agent.providerLabel,
      published: true,
      ownerOnly,
      grants,
      candidates: ownerOnly ? [] : candidatesFor(grants, access.members),
    };
  });
  const capReached = published.length >= MAX_PUBLISHED_AGENTS_PER_PERSON;
  const publishedIds = new Set(published.map((agent) => agent.agentId));
  const unpublished = capReached
    ? []
    : localAgents
      .filter((agent) => !publishedIds.has(agent.agentId))
      .map((agent): AgentGrantsAgent => ({
        agentId: agent.agentId,
        name: agent.name,
        providerLabel: agent.providerLabel,
        published: false,
        ownerOnly: agent.ownerOnly,
        grants: [],
        candidates: agent.ownerOnly ? [] : candidatesFor([], access.members),
      }))
      .sort(byName);
  return { kind: "agents", spaceId: access.spaceId, spaceTitle: access.spaceTitle, agents: [...published, ...unpublished], capReached };
}
