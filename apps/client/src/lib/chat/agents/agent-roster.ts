import type {
  ChatAgentPolicyRead,
  ChatAiAgentRead,
  ModelId,
  ModelOptionDefinition,
  ModelOptionSelection,
  ProviderFamilyId,
  ProviderModel,
} from "$lib/chat/contracts";
import { modelOptionRole } from "$lib/chat/composer/model";
import { integrationCompany, modelCompany } from "$lib/chat/composer/model-company";
import { isLineAlias, newestModelOfLine, type NamedModel, type OfferedModel } from "$lib/chat/models/model-lines";
import { orderedFamilyLines, sortCompanyModels } from "$lib/chat/models/model-order";
import { agentFollowedLine, agentModelLine } from "./agent-names";

/** The fields of an agent the roster reads. */
export type RosterAgent = Pick<ChatAiAgentRead, "agentKind" | "providerFamilyId" | "participant"> & {
  latestPolicy: Pick<ChatAgentPolicyRead, "modelId"> | null;
};

/** The agents of one provider family as Settings > Agents lists them. */
export interface FamilyAgentRoster<Agent extends RosterAgent> {
  /** The built-in agents of the family's model lines, such as `@Opus`, strongest line first. */
  lineAgents: Agent[];
  /** The agents a person named, by name. */
  namedAgents: Agent[];
  /** The agent of each catalog model, such as `@Opus 5.5`, by the model it runs. */
  modelAgents: ReadonlyMap<ModelId, Agent>;
}

/**
 * Splits the agents of `familyId` into line, named, and model agents.
 *
 * @param familyId The provider family.
 * @param agents Every known agent, archived ones included.
 * @param models The models the family's provider offers here, which order the lines of a company that ranks its catalog.
 * @param compareNames Orders named agents by display name, in the reader's locale.
 */
export function familyAgentRoster<Agent extends RosterAgent>(
  familyId: ProviderFamilyId,
  agents: readonly Agent[],
  models: readonly ProviderModel[],
  compareNames: (left: string, right: string) => number,
): FamilyAgentRoster<Agent> {
  const lines = orderedFamilyLines(familyId, models);
  const lineIndex = (agent: Agent): number => {
    const index = lines.indexOf(agentModelLine(agent) ?? "");
    return index === -1 ? lines.length : index;
  };
  const family = agents.filter((agent) => agent.providerFamilyId === familyId);
  const modelAgents = new Map<ModelId, Agent>();
  for (const agent of family) {
    const modelId = agent.latestPolicy?.modelId;
    if (agent.agentKind === "model" && modelId && !modelAgents.has(modelId)) modelAgents.set(modelId, agent);
  }
  return {
    lineAgents: family.filter((agent) => agent.agentKind === "line").sort((left, right) => lineIndex(left) - lineIndex(right)),
    namedAgents: family
      .filter((agent) => agent.agentKind === "custom")
      .sort((left, right) => compareNames(left.participant.displayName, right.participant.displayName)),
    modelAgents,
  };
}

/**
 * The model of `models` that `agent` runs now, the newest of its line for an agent that follows one, or `null` when the
 * catalog offers none.
 */
export function agentCatalogModel<Model extends OfferedModel>(agent: RosterAgent, models: readonly Model[]): Model | null {
  const line = agentFollowedLine(agent);
  if (line) return newestModelOfLine(agent.providerFamilyId, line, models);
  return models.find((model) => model.id === agent.latestPolicy?.modelId) ?? null;
}

/** The id the custom agent dialog gives an agent; built-in line and model agents derive readable ids instead. */
const REMOVABLE_AGENT_ID = /^agent:[0-9a-f]{32}$/;

/**
 * Whether a person can remove the agent. Only agents made in the custom agent dialog can be, which the backend checks
 * by id, since a built-in model agent whose model changed also reads as a custom agent.
 */
export function isRemovableAgent(agent: Pick<ChatAiAgentRead, "participant">): boolean {
  return REMOVABLE_AGENT_ID.test(agent.participant.id);
}

/**
 * The catalog models Settings > Agents lists as model agents. A model that is only another way to ask for a line of
 * the family, such as the `opus` alias, is left out, since the line agent already runs it.
 */
export function listedCatalogModels<Model extends NamedModel>(familyId: ProviderFamilyId, models: readonly Model[]): Model[] {
  return models.filter((model) => !isLineAlias(familyId, model));
}

/**
 * Orders the catalog `models` of `familyId` as Settings > Agents lists them: company by company, the provider's own
 * first, and within a company strongest first.
 */
export function sortCatalogModels<Model extends NamedModel>(familyId: ProviderFamilyId, models: readonly Model[]): Model[] {
  const own = integrationCompany(familyId).id;
  const groups = new Map<string, { order: number; models: Model[] }>();
  for (const model of models) {
    const company = modelCompany(familyId, model);
    const group = groups.get(company.id) ?? { order: company.id === own ? -1 : company.order, models: [] };
    group.models.push(model);
    groups.set(company.id, group);
  }
  return [...groups]
    .sort(([, left], [, right]) => left.order - right.order)
    .flatMap(([companyId, group]) => sortCompanyModels(familyId, companyId, group.models));
}

/** A model a custom agent can run, as the Custom agent dialog offers it. */
export interface CustomAgentModelChoice {
  /** The model id the agent stores: a model line, such as `opus`, or a catalog model id. */
  modelId: ModelId;
  /** The model line the choice follows, or `null` for one fixed catalog model. */
  line: string | null;
  /** The catalog model the choice runs now, whose options the dialog offers. */
  model: ProviderModel;
}

/**
 * The models a custom agent of `familyId` can run, in Settings > Agents order: each model line the catalog offers a
 * model of, strongest first, which always runs the line's newest model, then every listed catalog model.
 *
 * @param models The provider's catalog models that are still offered.
 */
export function customAgentModelChoices(
  familyId: ProviderFamilyId,
  models: readonly ProviderModel[],
): CustomAgentModelChoice[] {
  const lineChoices = orderedFamilyLines(familyId, models).flatMap((line) => {
    const model = newestModelOfLine(familyId, line, models);
    return model ? [{ modelId: line, line, model }] : [];
  });
  const catalogChoices = sortCatalogModels(familyId, listedCatalogModels(familyId, models))
    .map((model) => ({ modelId: model.id, line: null, model }));
  return [...lineChoices, ...catalogChoices];
}

/**
 * The label of the effort `selections` choose for a model with option `definitions`, or `null` when they choose none
 * or the model has no effort option.
 */
export function selectedEffortLabel(
  selections: readonly ModelOptionSelection[],
  definitions: readonly ModelOptionDefinition[],
): string | null {
  for (const definition of definitions) {
    if (definition.kind !== "choice" || modelOptionRole(definition) !== "effort") continue;
    const selected = selections.find((selection) => selection.key === definition.key)?.value;
    if (selected?.kind !== "choice") return null;
    return definition.options.find((option) => option.value === selected.value)?.label ?? selected.value;
  }
  return null;
}
