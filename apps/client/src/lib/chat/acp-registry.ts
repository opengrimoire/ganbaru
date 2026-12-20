import type { AcpRegistryAgentRead, AcpRegistryFamilyAgentRead, AcpRegistryRead } from "./contracts";
import { GENERIC_ACP_FAMILY_ID, type ProviderSetupDraft } from "./provider-setup";

/** The provider setting that remembers which registry agent a configuration was added from. */
const REGISTRY_AGENT_SETTING = "registryAgentId";

/** What the picker lists for a search. */
export interface AcpRegistryMatches {
  agents: AcpRegistryAgentRead[];
  /** Agents with a provider family of their own, listed only when a search names them. */
  familyAgents: AcpRegistryFamilyAgentRead[];
}

/** The agents whose name contains every word of `query`, ignoring case and accents, in alphabetical order. */
export function searchAcpRegistry(
  registry: AcpRegistryRead,
  query: string,
  compare: (left: string, right: string) => number,
): AcpRegistryMatches {
  const words = fold(query).split(/\s+/).filter(Boolean);
  const matching = <Agent extends { name: string }>(agents: readonly Agent[]): Agent[] => agents
    .filter((agent) => words.every((word) => fold(agent.name).includes(word)))
    .sort((left, right) => compare(left.name, right.name));
  return {
    agents: matching(registry.agents),
    familyAgents: words.length > 0 ? matching(registry.familyAgents) : [],
  };
}

/** The setup form's values for a picked agent. The person still reviews, tests, and saves them. */
export function acpRegistryAgentSetup(
  agent: AcpRegistryAgentRead,
): Pick<ProviderSetupDraft, "familyId" | "label" | "executable" | "launchArguments" | "environment" | "providerConfig"> {
  return {
    familyId: GENERIC_ACP_FAMILY_ID,
    label: agent.name,
    executable: agent.installedPath ?? agent.program,
    launchArguments: [...agent.launchArguments],
    environment: Object.entries(agent.environment).map(([name, value]) => ({
      key: `registry-${name}`,
      name,
      valueType: "text",
      value,
      credentialReference: "",
    })),
    providerConfig: { schemaVersion: 1, value: { [REGISTRY_AGENT_SETTING]: agent.id } },
  };
}

function fold(text: string): string {
  return text.normalize("NFKD").replace(/\p{Diacritic}/gu, "").toLowerCase().trim();
}
