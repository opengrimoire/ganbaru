/**
 * Whether an agent's model is still offered by its provider, and the name an agent shows when it is not.
 */
import type {
  ChatAiAgentRead,
  ChatParticipantId,
  ChatParticipantRead,
  ChatSettingsRead,
  ProviderModel,
} from "$lib/chat/contracts";
import {
  everyAccountHasLine,
  familyMaker,
  modelLine,
  newestModelOfLine,
} from "$lib/chat/models/model-lines";
import type { Translate } from "$lib/i18n/translator.svelte";
import { agentFollowedLine } from "./agent-names";
import { isPublishedAgentId } from "./agent-participant-id";
import { chatAgentCompany } from "./identity";

/** The fields of an agent that say which model it runs and which provider runs it. */
export type ModelAgent = Pick<
  ChatAiAgentRead,
  "agentKind" | "participant" | "providerFamilyId" | "latestPolicy" | "localProviderInstanceId" | "deviceProviderStatus"
>;

/** The settings fields the catalogs are read from. */
type ProviderCatalogs = Pick<ChatSettingsRead, "providerInstances">;

/** What a provider lists now, and whether that is everything it offers. */
interface OfferedCatalog {
  models: readonly ProviderModel[];
  complete: boolean;
}

/**
 * The models the provider of `agent` offers now, from this device's provider or from what the enrolled desktop that
 * would run the agent shares. It is `null` unless a working provider listed at least one model, so a failed
 * connection, a signed-out account, or an empty list never says that a model is gone.
 */
function offeredCatalog(agent: ModelAgent, settings: ProviderCatalogs): OfferedCatalog | null {
  if (agent.localProviderInstanceId) {
    const provider = settings.providerInstances.find((candidate) => (
      candidate.configuration.instanceId === agent.localProviderInstanceId
    ));
    const catalog = provider?.modelCatalog;
    const current = catalog && !catalog.stale && provider.configuration.enabled && provider.lastProbe?.state === "healthy";
    return current && catalog.models.length > 0 ? { models: catalog.models, complete: true } : null;
  }
  const shared = agent.deviceProviderStatus;
  return shared?.available && shared.models.length > 0
    ? { models: shared.models, complete: !shared.modelsPartial }
    : null;
}

/** Whether the vault has an agent of a model of `line`, which shows that some catalog offered the line. */
function lineWasOffered(familyId: string, line: string, agents: readonly ModelAgent[]): boolean {
  const maker = familyMaker(familyId);
  return maker !== null && agents.some((agent) => (
    agent.agentKind === "model"
    && agent.providerFamilyId === familyId
    && modelLine(maker, { id: agent.latestPolicy?.modelId ?? "", displayName: agent.participant.displayName }) === line
  ));
}

/** Whether a provider still offers the model an agent runs; `unknown` while no catalog can say so. */
export type AgentModelState = "offered" | "gone" | "unknown";

/**
 * Whether the provider of `agent` still offers the model it runs. An agent that follows a line, such as `@Opus`, loses
 * its model only when no model of the line is left. A built-in line agent that every account starts with also needs a
 * sign that the line was offered here, since an account's plan may never have included it. Another person's agent is
 * always `unknown`, since only its owner's devices know what its provider offers.
 *
 * @param agents Every known agent, archived ones included.
 */
export function agentModelState(
  agent: ModelAgent,
  agents: readonly ModelAgent[],
  settings: ProviderCatalogs,
): AgentModelState {
  if (isPublishedAgentId(agent.participant.id)) return "unknown";
  const catalog = offeredCatalog(agent, settings);
  if (!catalog) return "unknown";
  const { models } = catalog;
  const missing: AgentModelState = catalog.complete ? "gone" : "unknown";
  const familyId = agent.providerFamilyId;
  const line = agentFollowedLine(agent);
  if (line) {
    if (newestModelOfLine(familyId, line, models) !== null) return "offered";
    const neverOffered = agent.agentKind === "line"
      && everyAccountHasLine(familyId, line)
      && !lineWasOffered(familyId, line, agents);
    return neverOffered ? "offered" : missing;
  }
  const policy = agent.latestPolicy;
  if (!policy?.modelId || policy.providerManagedModel) return "offered";
  return models.some((model) => model.id === policy.modelId) ? "offered" : missing;
}

/** The agents of `agents` whose provider stopped offering their model. */
export function agentsWithoutModel(
  agents: readonly ModelAgent[],
  settings: ProviderCatalogs | null,
): ReadonlySet<ChatParticipantId> {
  if (!settings) return new Set();
  return new Set(agents
    .filter((agent) => agentModelState(agent, agents, settings) === "gone")
    .map((agent) => agent.participant.id));
}

/** The name of `participant` where agents are listed or picked, which says when its model is no longer offered. */
export function agentLabel(
  t: Translate,
  participant: Pick<ChatParticipantRead, "id" | "displayName">,
  withoutModel: ReadonlySet<ChatParticipantId>,
): string {
  return withoutModel.has(participant.id)
    ? t("chat.organization.deprecatedAgent", participant.displayName)
    : participant.displayName;
}

/** An agent whose model is gone, as the notifications list shows it. */
export interface WithdrawnAgent {
  agentId: ChatParticipantId;
  name: string;
  /** The provider icon family of its model's company, or `null` when unknown. */
  iconFamilyId: string | null;
}

/** What the current catalogs say about the agents in the person's channels. */
export interface ChannelAgentModels {
  /** The agents whose model is gone. */
  withdrawn: WithdrawnAgent[];
  /** The agents no catalog can say anything about now, such as those of a provider that is signed out. */
  undecided: ChatParticipantId[];
}

/**
 * Sorts out the agents that are on and in at least one channel by whether their provider still offers their model.
 *
 * @param agents Every known agent, archived ones included, since they show which lines were offered.
 */
export function channelAgentModels(agents: readonly ChatAiAgentRead[], settings: ProviderCatalogs): ChannelAgentModels {
  const read: ChannelAgentModels = { withdrawn: [], undecided: [] };
  for (const agent of agents) {
    if (agent.channelCount === 0 || agent.participant.archivedAt !== null) continue;
    const agentId = agent.participant.id;
    const state = agentModelState(agent, agents, settings);
    if (state === "unknown") read.undecided.push(agentId);
    if (state === "gone") {
      const iconFamilyId = chatAgentCompany(agentId, agents, settings)?.iconFamilyId ?? null;
      read.withdrawn.push({ agentId, name: agent.participant.displayName, iconFamilyId });
    }
  }
  return read;
}
