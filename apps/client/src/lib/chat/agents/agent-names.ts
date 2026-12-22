import type { ChatAgentPolicyRead, ChatAiAgentRead } from "$lib/chat/contracts";
import { familyModelLines, isModelLineName } from "$lib/chat/models/model-lines";

/** The longest name a named agent can carry, in characters. */
export const MAX_AGENT_NAME_CHARACTERS = 32;

/** Why a name cannot name a new agent. */
export type AgentNameProblem = "empty" | "tooLong" | "characters" | "taken";

/**
 * Checks a name for a new named agent the way the vault does: trimmed, at most {@link MAX_AGENT_NAME_CHARACTERS}
 * characters, no spaces, control characters, or `@`, and different, ignoring case, from every model line and from
 * `takenNames`, which should hold every agent's name, archived ones included, and every provider family's id and name.
 *
 * @param name The name as typed.
 * @param takenNames The names other agents already carry.
 * @returns The first problem, or `null` when the name can be used.
 */
export function agentNameProblem(name: string, takenNames: readonly string[]): AgentNameProblem | null {
  const trimmed = name.trim();
  if (!trimmed) return "empty";
  if ([...trimmed].length > MAX_AGENT_NAME_CHARACTERS) return "tooLong";
  if (/[\s\p{Cc}@]/u.test(trimmed)) return "characters";
  const normalized = trimmed.toLowerCase();
  if (isModelLineName(trimmed) || takenNames.some((taken) => taken.trim().toLowerCase() === normalized)) return "taken";
  return null;
}

/**
 * The model line a built-in line agent runs, or `null` for any other agent. The line is the first word of the fixed
 * name, since a line whose name a person's agent already carries adds its provider, as in `Krypton Google`.
 */
export function agentModelLine(agent: Pick<ChatAiAgentRead, "agentKind" | "providerFamilyId" | "participant">): string | null {
  if (agent.agentKind !== "line") return null;
  const line = agent.participant.displayName.trim().toLowerCase().split(/\s+/u)[0];
  return familyModelLines(agent.providerFamilyId).includes(line) ? line : null;
}

/** The fields of an agent that say which model line it follows. */
export type LineFollower = Pick<ChatAiAgentRead, "agentKind" | "providerFamilyId" | "participant"> & {
  latestPolicy: Pick<ChatAgentPolicyRead, "modelId"> | null;
};

/**
 * The model line whose newest model `agent` runs: the one of a built-in line agent, or the one a person's own agent
 * stores in place of a model id. It is `null` for an agent of one fixed model.
 */
export function agentFollowedLine(agent: LineFollower): string | null {
  if (agent.agentKind === "line") return agentModelLine(agent);
  const modelId = agent.latestPolicy?.modelId ?? null;
  return modelId && familyModelLines(agent.providerFamilyId).includes(modelId) ? modelId : null;
}
