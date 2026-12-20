import type {
  ProviderFamilyId,
  ProviderFamilyMetadataRead,
  ProviderHomeSetting,
  ProviderInstanceConfig,
  ProviderInstanceId,
  ProviderInstanceRead,
  VersionedJson,
} from "./contracts";
import { isLoopbackHostname } from "./workspace/loopback";

export type ProviderEnvironmentValueType = "text" | "secret" | "inherit";

export interface ProviderEnvironmentDraft {
  key: string;
  name: string;
  valueType: ProviderEnvironmentValueType;
  value: string;
  credentialReference: string;
}

export interface ProviderSetupDraft {
  familyId: string;
  label: string;
  instanceId: string;
  executable: string;
  providerHome: string;
  launchArguments: string[];
  environment: ProviderEnvironmentDraft[];
  providerConfig: VersionedJson;
}

export interface ProviderSetupValidation {
  fields: Readonly<Record<string, string>>;
  valid: boolean;
}

const INSTANCE_ID_PATTERN = /^[a-z0-9]+(?:[._-][a-z0-9]+)*$/;
const ENVIRONMENT_NAME_PATTERN = /^[A-Za-z_][A-Za-z0-9_]*$/;
const MAX_ARGUMENTS = 64;

/**
 * Name segments that mark an environment variable as secret-like; mirrors
 * `ganbaru_chat_contracts::secret_names::SECRET_NAME_SEGMENTS`. Plurals such as `TOKENS` are left out
 * so limits like `MAX_THINKING_TOKENS` stay ordinary.
 */
const SECRET_NAME_SEGMENTS: ReadonlySet<string> = new Set([
  "APIKEY",
  "AUTH",
  "CREDENTIAL",
  "CREDENTIALS",
  "KEY",
  "PASSPHRASE",
  "PASSWD",
  "PASSWORD",
  "PAT",
  "SECRET",
  "TOKEN",
]);

/**
 * Variables that carry a vendor account's sign-in token; mirrors
 * `ganbaru_chat_contracts::secret_names::VENDOR_SIGN_IN_TOKEN_VARIABLES`.
 */
const VENDOR_SIGN_IN_TOKEN_VARIABLES: ReadonlySet<string> = new Set(["CLAUDE_CODE_OAUTH_TOKEN"]);

/** Family identifier of the generic Agent Client Protocol integration. */
export const GENERIC_ACP_FAMILY_ID: ProviderFamilyId = "acp";

/**
 * Returns the label presented for a provider family.
 *
 * Vendor families keep the brand name their driver reports. The generic ACP family has no brand,
 * so it uses the localized label supplied by the caller.
 *
 * @param family - Provider family metadata reported by the backend.
 * @param genericAcpName - Localized label for the generic ACP family.
 * @returns The label shown in settings and pickers.
 */
export function providerFamilyDisplayName(
  family: { familyId: string; displayName: string },
  genericAcpName: string,
): string {
  return family.familyId === GENERIC_ACP_FAMILY_ID ? genericAcpName : family.displayName;
}

/** The parts of a configuration that name the program it runs. */
type ProviderCliSource = { configuration: Pick<ProviderInstanceRead["configuration"], "executable">; lastProbe: { version: string | null } | null };

/** The program name a family runs when nothing else names one. */
export function providerFamilyCliName(family: Pick<ProviderFamilyMetadataRead, "familyId" | "defaultExecutableCandidates">): string {
  return family.defaultExecutableCandidates[0] || family.familyId;
}

/** The program name a configuration runs, from the last part of its executable path. */
export function providerCliName(
  family: Pick<ProviderFamilyMetadataRead, "familyId" | "defaultExecutableCandidates">,
  provider: ProviderCliSource,
): string {
  const executable = provider.configuration.executable.trim().replaceAll("\\", "/");
  return executable.split("/").at(-1) || providerFamilyCliName(family);
}

/** The program name a configuration runs, followed by its version once a probe read it. */
export function providerCliSummary(
  family: Pick<ProviderFamilyMetadataRead, "familyId" | "defaultExecutableCandidates">,
  provider: ProviderCliSource,
): string {
  const cliName = providerCliName(family, provider);
  return provider.lastProbe?.version ? `${cliName} ${provider.lastProbe.version}` : cliName;
}

/** Whether an environment variable name looks like it holds a secret, compared per underscore segment. */
export function isSecretLikeEnvironmentName(name: string): boolean {
  return name.split("_").some((segment) => SECRET_NAME_SEGMENTS.has(segment.toUpperCase()));
}

/** Whether a variable carries a vendor account's sign-in token, which Ganbaru only inherits and never stores. */
export function isVendorSignInTokenVariable(name: string): boolean {
  return VENDOR_SIGN_IN_TOKEN_VARIABLES.has(name.toUpperCase());
}

/**
 * Whether a row stores a secret-like value as plaintext portable config. This only drives a
 * warning: name matching cannot tell credentials from ordinary settings, so the value stays valid.
 * Vendor sign-in tokens are left out because validation refuses them.
 */
export function storesPlaintextSecret(row: ProviderEnvironmentDraft): boolean {
  return row.valueType === "text" && row.value.length > 0 && isSecretLikeEnvironmentName(row.name)
    && !isVendorSignInTokenVariable(row.name);
}

/**
 * Whether an environment row is still untouched: no name, no value, and no stored secret. Validation and saving skip
 * blank rows, so adding a row never blocks the form before the user fills it in.
 */
export function isBlankEnvironmentRow(row: ProviderEnvironmentDraft): boolean {
  return row.name.trim().length === 0 && row.value.length === 0 && row.credentialReference.length === 0;
}

export function createProviderSetupDraft(): ProviderSetupDraft {
  return {
    familyId: "",
    label: "",
    instanceId: "",
    executable: "",
    providerHome: "",
    launchArguments: [],
    environment: [],
    providerConfig: { schemaVersion: 1, value: {} },
  };
}

export function providerInstanceIdFromLabel(label: string): string {
  return label
    .trim()
    .toLowerCase()
    .normalize("NFKD")
    .replace(/\p{Diacritic}/gu, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 80);
}

/**
 * Checks a provider form before it is saved.
 *
 * @param draft - The form's current values.
 * @param existingInstanceIds - Instance IDs already in use.
 * @param home - How the draft's family learns its sign-in folder, from its backend metadata.
 * @param editingInstanceId - The instance the form edits, or null for a new one.
 * @returns The error of each invalid field and whether the form can be saved.
 */
export function validateProviderSetup(
  draft: ProviderSetupDraft,
  existingInstanceIds: ReadonlySet<string>,
  home: ProviderHomeSetting | null,
  editingInstanceId: string | null = null,
): ProviderSetupValidation {
  const fields: Record<string, string> = {};
  if (!draft.familyId) fields.familyId = "Choose a provider family.";
  if (!draft.label.trim()) fields.label = "Enter an instance label.";
  if (!INSTANCE_ID_PATTERN.test(draft.instanceId)) {
    fields.instanceId = "Use lowercase letters, numbers, dots, underscores, or hyphens.";
  } else if (existingInstanceIds.has(draft.instanceId) && draft.instanceId !== editingInstanceId) {
    fields.instanceId = "This provider instance ID is already in use.";
  }
  if (!draft.executable.trim()) fields.executable = "Enter or select the provider executable.";
  if (draft.launchArguments.length > MAX_ARGUMENTS) {
    fields.launchArguments = `Use no more than ${MAX_ARGUMENTS} launch arguments.`;
  }
  draft.launchArguments.forEach((argument, index) => {
    if (argument.includes("\0")) fields[`launchArguments.${index}`] = "Arguments cannot contain null characters.";
  });

  const names = new Set<string>();
  for (const row of draft.environment) {
    if (isBlankEnvironmentRow(row)) continue;
    const field = `environment.${row.key}`;
    if (!ENVIRONMENT_NAME_PATTERN.test(row.name)) {
      fields[`${field}.name`] = "Enter a valid environment variable name.";
    } else if (names.has(row.name)) {
      fields[`${field}.name`] = "Environment variable names must be unique.";
    } else {
      names.add(row.name);
    }
    if (home !== null && home.variable === row.name && (home.reserved || draft.providerHome.trim())) {
      fields[`${field}.name`] = `${home.variable} must be configured with the dedicated home field.`;
    }
    if (row.valueType === "text" && row.value.length === 0) {
      fields[`${field}.value`] = "Enter a value or remove this row.";
    }
    if (row.valueType !== "inherit" && isVendorSignInTokenVariable(row.name)) {
      fields[`${field}.value`] = "Ganbaru does not store account sign-in tokens. Inherit this variable instead.";
    } else if (row.valueType === "secret" && !row.credentialReference) {
      fields[`${field}.value`] = "Store a secret value before saving.";
    }
  }

  validateProviderSpecificFields(draft, fields);
  return { fields, valid: Object.keys(fields).length === 0 };
}

export function providerConfigurationFromDraft(
  draft: ProviderSetupDraft,
  current?: ProviderInstanceConfig,
): ProviderInstanceConfig {
  const environment: Record<string, string> = {};
  const credentialReferences: Record<string, string> = {};
  for (const row of draft.environment) {
    if (isBlankEnvironmentRow(row)) continue;
    if (row.valueType === "text") environment[row.name] = row.value;
    if (row.valueType === "inherit") environment[row.name] = `inherit:${row.name}`;
    if (row.valueType === "secret") credentialReferences[row.name] = row.credentialReference;
  }
  return {
    schemaVersion: 1,
    instanceId: draft.instanceId as ProviderInstanceId,
    familyId: draft.familyId as ProviderFamilyId,
    label: draft.label.trim(),
    enabled: current?.enabled ?? true,
    executable: draft.executable.trim(),
    providerHome: draft.providerHome.trim() || null,
    launchArguments: draft.launchArguments.filter((argument) => argument.length > 0),
    environment,
    credentialReferences,
    providerConfig: draft.providerConfig,
  };
}

function validateProviderSpecificFields(
  draft: ProviderSetupDraft,
  fields: Record<string, string>,
): void {
  const config = draft.providerConfig.value;
  if (typeof config !== "object" || config === null || Array.isArray(config)) {
    fields.providerConfig = "Provider connection settings must be an object.";
    return;
  }
  if (draft.familyId === "cursor") {
    const endpoint = config.endpoint;
    if (endpoint !== undefined && endpoint !== null && (typeof endpoint !== "string" || !isSafeHttpEndpoint(endpoint))) {
      fields["providerConfig.endpoint"] = "Enter an HTTPS endpoint or a loopback HTTP endpoint.";
    }
  }
  if (draft.familyId === "opencode") {
    const mode = config.mode;
    if (mode !== "local" && mode !== "external") {
      fields["providerConfig.mode"] = "Choose local or external mode.";
    }
    if (mode === "external") {
      const serverUrl = config.serverUrl;
      const origin = typeof serverUrl === "string" ? parseHttpOrigin(serverUrl) : null;
      if (!origin) {
        fields["providerConfig.serverUrl"] = "Enter an HTTP or HTTPS server origin.";
      } else if (!origin.secure && !origin.loopback && config.allowInsecureExternalHttp !== true) {
        fields["providerConfig.allowInsecureExternalHttp"] = "Confirm the insecure external HTTP connection.";
      }
      if (config.confirmExternalWorkspaceAccess !== true) {
        fields["providerConfig.confirmExternalWorkspaceAccess"] = "Confirm external workspace access.";
      }
    }
  }
}

function isSafeHttpEndpoint(value: string): boolean {
  const origin = parseHttpOrigin(value);
  return origin !== null && (origin.secure || origin.loopback);
}

function parseHttpOrigin(value: string): { secure: boolean; loopback: boolean } | null {
  try {
    const url = new URL(value);
    if (
      !["http:", "https:"].includes(url.protocol)
      || url.username
      || url.password
      || url.search
      || url.hash
      || !["", "/"].includes(url.pathname)
    ) {
      return null;
    }
    const loopback = isLoopbackHostname(url.hostname);
    return { secure: url.protocol === "https:", loopback };
  } catch {
    return null;
  }
}
