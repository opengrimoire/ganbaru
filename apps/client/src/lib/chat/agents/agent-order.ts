import type { ProviderFamilyMetadataRead, ProviderInstanceRead } from "$lib/chat/contracts";
import { familiesInPickerOrder, providersInPickerOrder } from "$lib/chat/composer/model-picker-model";
import { familyAgentRoster, sortCatalogModels, type RosterAgent } from "./agent-roster";

/**
 * Orders `agents` as Settings > Agents > Providers lists them: family by family in model picker order, and within a
 * family the line agents, then the named agents by name, then the model agents in the order of the family's catalog.
 * A model agent whose model no catalog lists follows the catalog ones by name, and so does every model agent of a
 * family no provider has a catalog for. Agents of a family the settings do not describe come last, family by family
 * in the order they first appear.
 *
 * @param agents The agents to order.
 * @param families The provider families the settings describe, in backend order.
 * @param providers The configured provider instances, whose order and catalogs decide family and model order.
 * @param nowMs The current instant, which decides provider readiness.
 * @param compareNames Orders display names in the reader's locale.
 */
export function agentsInSettingsOrder<Agent extends RosterAgent>(
  agents: readonly Agent[],
  families: readonly Pick<ProviderFamilyMetadataRead, "familyId">[],
  providers: readonly ProviderInstanceRead[],
  nowMs: number,
  compareNames: (left: string, right: string) => number,
): Agent[] {
  const orderedProviders = providersInPickerOrder(providers, nowMs);
  const familyIds = familiesInPickerOrder(families, orderedProviders, nowMs).map((family) => family.familyId);
  for (const agent of agents) {
    if (!familyIds.includes(agent.providerFamilyId)) familyIds.push(agent.providerFamilyId);
  }
  return familyIds.flatMap((familyId) => familyAgentsInOrder(familyId, agents, orderedProviders, compareNames));
}

function familyAgentsInOrder<Agent extends RosterAgent>(
  familyId: string,
  agents: readonly Agent[],
  orderedProviders: readonly ProviderInstanceRead[],
  compareNames: (left: string, right: string) => number,
): Agent[] {
  const roster = familyAgentRoster(familyId, agents, compareNames);
  const catalog = orderedProviders.find((provider) => (
    provider.configuration.familyId === familyId && provider.modelCatalog !== null
  ))?.modelCatalog?.models ?? [];
  const modelRank = new Map(sortCatalogModels(familyId, catalog, compareNames).map((model, index) => [model.id, index]));
  const rankOf = (agent: Agent): number => {
    const modelId = agent.latestPolicy?.modelId;
    return (modelId ? modelRank.get(modelId) : undefined) ?? modelRank.size;
  };
  const modelAgents = agents
    .filter((agent) => agent.providerFamilyId === familyId && agent.agentKind === "model")
    .sort((left, right) => rankOf(left) - rankOf(right)
      || compareNames(left.participant.displayName, right.participant.displayName));
  return [...roster.lineAgents, ...roster.namedAgents, ...modelAgents];
}
