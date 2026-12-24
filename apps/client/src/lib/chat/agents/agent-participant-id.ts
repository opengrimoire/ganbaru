/** Hexadecimal digits that end every agent participant id. */
const AGENT_ID_DIGITS = /^[0-9a-f]{32}$/;
/** The base64url digest of the owner's person id inside a published agent id. */
const OWNER_DIGEST = /^[A-Za-z0-9_-]{32}$/;
/** Prefixes of the agent ids that end in 32 hexadecimal digits: named, line, and catalog agents. */
const LOCAL_AGENT_PREFIXES = ["agent:", "agent-model:", "agent-catalog:"] as const;
const PUBLISHED_AGENT_PREFIX = "agent-of:";

/**
 * Whether `value` has the shape of a Chat agent's participant id, as the native side checks it: an agent the person
 * named, a built-in line or catalog agent, or an agent published into a shared space, which names its owner's digest.
 */
export function isAgentParticipantId(value: unknown): value is string {
  if (typeof value !== "string") return false;
  const local = LOCAL_AGENT_PREFIXES.find((prefix) => value.startsWith(prefix));
  if (local !== undefined) return AGENT_ID_DIGITS.test(value.slice(local.length));
  if (!value.startsWith(PUBLISHED_AGENT_PREFIX)) return false;
  const rest = value.slice(PUBLISHED_AGENT_PREFIX.length);
  const separator = rest.indexOf(":");
  return separator === 32 && OWNER_DIGEST.test(rest.slice(0, separator)) && AGENT_ID_DIGITS.test(rest.slice(separator + 1));
}

/** Whether `agentId` is an agent another person published into a shared space. */
export function isPublishedAgentId(agentId: string): boolean {
  return agentId.startsWith(PUBLISHED_AGENT_PREFIX);
}
