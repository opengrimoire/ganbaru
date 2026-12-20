import type {
  CredentialReferenceId,
  JsonValue,
  ModelAvailability,
  ModelCatalogSource,
  ModelId,
  ProviderCapability,
  ProviderFamilyId,
  ProviderImplementationStatus,
  ProviderInstallShell,
  ProviderMaturity,
  ProviderInstanceId,
  ProbeState,
  ProviderAccountPlan,
  ProviderAuthSource,
  ProviderVersionAdmission,
  UtcTimestamp,
  VersionedJson,
} from "./common";

export interface ProviderInstanceConfig {
  schemaVersion: number;
  instanceId: ProviderInstanceId;
  familyId: ProviderFamilyId;
  label: string;
  enabled: boolean;
  executable: string;
  providerHome: string | null;
  launchArguments: string[];
  environment: Record<string, string>;
  credentialReferences: Record<string, CredentialReferenceId>;
  providerConfig: VersionedJson;
  [unknownField: string]: unknown;
}

export interface ProviderCapabilitySupport {
  capability: ProviderCapability;
  supported: boolean;
  explanation: string | null;
}

export interface ProviderCapabilities {
  entries: ProviderCapabilitySupport[];
}

export interface ProviderAuthoritySupport {
  isolatedConversation: boolean;
  internalHostTools: boolean;
  denyShell: boolean;
  readOnlyRoot: boolean;
  writableRoot: boolean;
  confinedCommands: boolean;
  networkBoundary: boolean;
  classifiedPublish: boolean;
  /** Every shell command the provider can run reaches Ganbaru for the person to approve. */
  personApprovedCommands: boolean;
}

/** A provider's own install instructions for its CLI. */
export interface ProviderInstallGuide {
  /** The terminal this platform runs the commands in. */
  shell: ProviderInstallShell;
  /** The installer command the provider documents for this platform's terminal. */
  command: string;
  /** The command that signs the person in to their provider account once the CLI is installed. */
  signInCommand: string;
  /** The sign-in command for a terminal opened right after the installer ran, which names the installed program by its folder when the installer leaves that folder off `PATH`. */
  signInAfterInstallCommand: string;
  /** The provider documentation page about installing the CLI, always `https`. */
  docsUrl: string;
  /** A tool the installer needs that this device lacks, installed first; `null` when nothing is missing. */
  requirement: ProviderInstallRequirement | null;
}

/** A tool a provider installer needs, such as Node.js for an npm package. */
export interface ProviderInstallRequirement {
  /** The tool's name as people know it. */
  name: string;
  /** The program discovery looks for to tell whether the tool is installed. */
  program: string;
  /** The command that installs the tool in the guide's terminal. */
  command: string;
}

/** A newer provider CLI release than the last probe found, inside the family's supported range. */
export interface ProviderUpdateRead {
  instanceId: ProviderInstanceId;
  currentVersion: string;
  latestVersion: string;
  /** The provider's own update command, as the person would type it; null for an agent whose newer release only the ACP registry names. */
  updateCommand: string | null;
  /** Whether Ganbaru can run the update; `false` when a package manager or the system owns the install. */
  runsInApp: boolean;
  /** The provider's notes for the new release, or its changelog page; null when it publishes no changelog for the CLI. */
  changelogUrl: string | null;
}

/** How running a provider's update command ended. */
export interface ProviderUpdateRunRead {
  successful: boolean;
  /** The last lines a failed update wrote. */
  output: string | null;
}

/** How a provider's CLI learns which folder keeps its sign-in. */
export interface ProviderHomeSetting {
  /** The environment variable the CLI reads the folder from. */
  variable: string;
  /** Whether a configuration may set the folder only through its home field, never as an environment variable. */
  reserved: boolean;
}

export interface ProviderFamilyMetadataRead {
  familyId: ProviderFamilyId;
  displayName: string;
  configurationSchemaVersion: number;
  supportedPlatforms: string[];
  minimumTestedCliVersion: string | null;
  maximumTestedCliVersion: string | null;
  /** The command that updates the provider CLI, shown next to version notices. */
  updateCommand: string | null;
  /** How to install the provider CLI on this platform, shown when its program is missing. */
  installGuide: ProviderInstallGuide | null;
  defaultExecutableCandidates: string[];
  /** The folder the CLI keeps its sign-in in, which a configuration can replace. */
  home: ProviderHomeSetting | null;
  /** Whether agent runs keep only the listed preferences of the CLI's configuration file, so a value that fails its check is skipped. */
  filtersPreferences: boolean;
  /** Whether an installed CLI gets a configuration without the person asking for one. */
  automaticSetup: boolean;
  implementationStatus: ProviderImplementationStatus;
  maturity: ProviderMaturity;
  protocolName: string;
  potentialCapabilities: ProviderCapability[];
  unavailableReason: string | null;
}

export interface ProviderProbeResult {
  instanceId: ProviderInstanceId;
  state: ProbeState;
  version: string | null;
  negotiatedProtocolVersion: string | null;
  accountLabel: string | null;
  authSource: ProviderAuthSource | null;
  /** The account's plan, or `null` when the provider does not report it. */
  accountPlan: ProviderAccountPlan | null;
  capabilities: ProviderCapabilities;
  authoritySupport: ProviderAuthoritySupport;
  checkedAt: UtcTimestamp;
  detail: string | null;
  versionAdmission: ProviderVersionAdmission | null;
  /** The oldest CLI version agent runs on this device accept, present only when the probed version is older. */
  agentMinimumVersion: string | null;
  /** The command that brings the probed version into the supported range, or `null` when the family's own does. */
  updateCommand: string | null;
}

export interface ModelChoiceOption {
  value: string;
  label: string;
  description: string | null;
}

interface ModelOptionBase {
  key: string;
  label: string;
  description: string | null;
}

export type ModelOptionDefinition =
  | (ModelOptionBase & { kind: "boolean"; defaultValue: boolean | null })
  | (ModelOptionBase & { kind: "choice"; options: ModelChoiceOption[]; defaultValue: string | null })
  | (ModelOptionBase & { kind: "multiple_choice"; options: ModelChoiceOption[]; defaultValue: string[] })
  | (ModelOptionBase & { kind: "integer_range"; minimum: number; maximum: number; step: number; defaultValue: number | null })
  | (ModelOptionBase & { kind: "text"; defaultValue: string | null; allowEmpty: boolean })
  | { kind: "unknown"; key: string; label: string; rawKind: string; schemaVersion: number; data: JsonValue };

export type ModelOptionValue =
  | { kind: "boolean"; value: boolean }
  | { kind: "choice"; value: string }
  | { kind: "multiple_choice"; value: string[] }
  | { kind: "integer"; value: number }
  | { kind: "text"; value: string }
  | { kind: "unknown"; value: VersionedJson };

export interface ModelOptionSelection {
  key: string;
  value: ModelOptionValue;
}

export interface ProviderModel {
  id: ModelId;
  displayName: string;
  description: string | null;
  contextLimit: number | null;
  availability: ModelAvailability;
  capabilities: ProviderCapability[];
  options: ModelOptionDefinition[];
}

export interface ProviderModelCatalog {
  instanceId: ProviderInstanceId;
  models: ProviderModel[];
  /** The entry of `models` that runs when nothing names a model, chosen instead of the provider's changing default. */
  recommendedModelId: ModelId | null;
  source: ModelCatalogSource;
  discoveredAt: UtcTimestamp;
  stale: boolean;
}
