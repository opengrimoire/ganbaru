import type { ProviderFamilyId } from "./common";

/** The agents of the public ACP registry that this device can add, downloaded at most once a day. */
export interface AcpRegistryRead {
  /** When the list was downloaded, in milliseconds since the Unix epoch. */
  fetchedAtMs: number;
  /** Whether the list is older than a day because the registry could not be read now. */
  stale: boolean;
  agents: AcpRegistryAgentRead[];
  /** Agents with a provider family of their own in Ganbaru, which a search leads to. */
  familyAgents: AcpRegistryFamilyAgentRead[];
}

/** One agent that runs on this platform, with the configuration that picking it fills in. */
export interface AcpRegistryAgentRead {
  id: string;
  name: string;
  version: string;
  description: string;
  authors: string[];
  license: string | null;
  /** The vendor's page for the agent, always `https`. */
  pageUrl: string | null;
  /** Where this device already has the program, or null when the search finds none. */
  installedPath: string | null;
  /** The program name the registry suggests, which the search path resolves. */
  program: string;
  launchArguments: string[];
  environment: Record<string, string>;
  /** The command that installs the exact listed version, or null for an agent offered only as a download. */
  installCommand: string | null;
}

/** A registry entry whose agent has a provider family of its own. */
export interface AcpRegistryFamilyAgentRead {
  id: string;
  name: string;
  familyId: ProviderFamilyId;
}
