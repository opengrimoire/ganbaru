/**
 * Whether the provider account an agent runs on offers its model, and the note an agent shows when it does not. A
 * catalog lists what one account can use, so a missing model may be retired or may need another plan, and nothing here
 * says which.
 */
import type {
  ChatAiAgentRead,
  ChatParticipantId,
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
import { CHAT_LOCAL_EXECUTION, agentNeedsSetupHere } from "./agent-setup";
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

/**
 * Whether `agent` is a built-in line agent whose line this vault never saw offered. Every account starts with these
 * agents, so its plan may never have included the line. An agent of a model of the line shows that a catalog offered it.
 */
function lineNeverOffered(agent: ModelAgent, agents: readonly ModelAgent[]): boolean {
  const familyId = agent.providerFamilyId;
  const line = agentFollowedLine(agent);
  if (agent.agentKind !== "line" || !line || !everyAccountHasLine(familyId, line)) return false;
  const maker = familyMaker(familyId);
  return maker === null || !agents.some((other) => (
    other.agentKind === "model"
    && other.providerFamilyId === familyId
    && modelLine(maker, { id: other.latestPolicy?.modelId ?? "", displayName: other.participant.displayName }) === line
  ));
}

/** Whether the account an agent runs on offers its model; `unknown` while no catalog can say so. */
export type AgentModelState = "offered" | "missing" | "unknown";

/**
 * Whether the account `agent` runs on offers its model. An agent that follows a line, such as `@Opus`, misses its model
 * only when the account offers no model of the line. Another person's agent is always `unknown`, since only its owner's
 * devices know what its provider offers.
 */
export function agentModelState(agent: ModelAgent, settings: ProviderCatalogs): AgentModelState {
  if (isPublishedAgentId(agent.participant.id)) return "unknown";
  const catalog = offeredCatalog(agent, settings);
  if (!catalog) return "unknown";
  const { models } = catalog;
  const missing: AgentModelState = catalog.complete ? "missing" : "unknown";
  const line = agentFollowedLine(agent);
  if (line) return newestModelOfLine(agent.providerFamilyId, line, models) !== null ? "offered" : missing;
  const policy = agent.latestPolicy;
  if (!policy?.modelId || policy.providerManagedModel) return "offered";
  return models.some((model) => model.id === policy.modelId) ? "offered" : missing;
}

/** The agents of `agents` whose account does not offer their model. */
export function agentsWithoutModel(
  agents: readonly ModelAgent[],
  settings: ProviderCatalogs | null,
): ReadonlySet<ChatParticipantId> {
  if (!settings) return new Set();
  return new Set(agents
    .filter((agent) => agentModelState(agent, settings) === "missing")
    .map((agent) => agent.participant.id));
}

/**
 * The secondary text beside an agent that needs setup on this device, or `null`. Rows that list or add agents show a
 * missing model as a mark after the name instead, through `ChatAgentMarks`.
 */
export function agentSetupNote(
  t: Translate,
  agent: Pick<ChatAiAgentRead, "configurationState">,
  localExecution = CHAT_LOCAL_EXECUTION,
): string | null {
  return agentNeedsSetupHere(agent.configurationState, localExecution) ? t("chat.organization.needsSetup") : null;
}

/** Why `agent` cannot start work here, as the text under its name in the `@` menu, or `null` when nothing stops it. */
export function agentNote(
  t: Translate,
  agent: Pick<ChatAiAgentRead, "participant" | "configurationState">,
  withoutModel: ReadonlySet<ChatParticipantId>,
  localExecution = CHAT_LOCAL_EXECUTION,
): string | null {
  return agentSetupNote(t, agent, localExecution)
    ?? (withoutModel.has(agent.participant.id) ? t("chat.organization.modelNotOnAccount") : null);
}

/** An agent that lost its model, as the notifications list shows it. */
export interface WithdrawnAgent {
  agentId: ChatParticipantId;
  name: string;
  /** The provider icon family of its model's company, or `null` when unknown. */
  iconFamilyId: string | null;
}

/** What the current catalogs say about the agents in the person's channels. */
export interface ChannelAgentModels {
  /** The agents whose account offered their model before and does not now. */
  withdrawn: WithdrawnAgent[];
  /** The agents no catalog can say anything about now, such as those of a provider that is signed out. */
  undecided: ChatParticipantId[];
}

/**
 * Sorts out the agents that are on and in at least one channel by whether their account still offers their model. A
 * line the account never offered is not reported, since nothing changed for the person.
 *
 * @param agents Every known agent, archived ones included, since they show which lines were offered.
 */
export function channelAgentModels(agents: readonly ChatAiAgentRead[], settings: ProviderCatalogs): ChannelAgentModels {
  const read: ChannelAgentModels = { withdrawn: [], undecided: [] };
  for (const agent of agents) {
    if (agent.channelCount === 0 || agent.participant.archivedAt !== null) continue;
    const agentId = agent.participant.id;
    const state = agentModelState(agent, settings);
    if (state === "unknown") read.undecided.push(agentId);
    if (state === "missing" && !lineNeverOffered(agent, agents)) {
      const iconFamilyId = chatAgentCompany(agentId, agents, settings)?.iconFamilyId ?? null;
      read.withdrawn.push({ agentId, name: agent.participant.displayName, iconFamilyId });
    }
  }
  return read;
}
