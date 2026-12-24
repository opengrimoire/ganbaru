import type { ModelCompanyId } from "./composer/model-company";
import type { KnownProviderFamily, ProviderFamilyId, VersionedJson } from "./contracts";

/** Kinds of provider documentation Settings links to. */
export type ProviderDocKind = "settings" | "instructions";

export interface ProviderDocLink {
  kind: ProviderDocKind;
  url: string;
}

/** Catalog names of the notes about who signs in through a family. */
export type ProviderSignInNote = "cursorAccounts";

/** What the interface adds to the family metadata the backend reports. */
export interface ProviderFamilyPresentation {
  /** The company shown for the family's configurations, and for its models that name no other company. */
  company: ModelCompanyId;
  /** Official documentation of the CLI's user configuration. Every URL must also be in the desktop opener scope. */
  docLinks: readonly ProviderDocLink[];
  /** Other accounts the CLI's sign-in takes, which the setup steps name. */
  signInNote?: ProviderSignInNote;
  /** The connection settings a new configuration starts with. */
  defaultConfiguration: VersionedJson["value"];
}

/**
 * The interface's record of each provider family. Names, programs, versions, setup steps, and
 * sign-in folders come from the backend metadata instead.
 */
export const PROVIDER_FAMILIES: Readonly<Record<KnownProviderFamily, ProviderFamilyPresentation>> = {
  codex: {
    company: "openai",
    docLinks: [
      { kind: "settings", url: "https://developers.openai.com/codex/config-reference" },
      { kind: "instructions", url: "https://learn.chatgpt.com/docs/agent-configuration/agents-md" },
    ],
    defaultConfiguration: { refreshMcpBeforeTurn: false },
  },
  claude: {
    company: "anthropic",
    docLinks: [
      { kind: "settings", url: "https://code.claude.com/docs/en/settings" },
      { kind: "instructions", url: "https://code.claude.com/docs/en/memory" },
    ],
    defaultConfiguration: {},
  },
  google: {
    company: "google",
    docLinks: [
      { kind: "settings", url: "https://antigravity.google/docs/settings/?tab=cli" },
      { kind: "instructions", url: "https://antigravity.google/docs/rules/" },
    ],
    defaultConfiguration: {},
  },
  grok: {
    company: "xai",
    docLinks: [
      { kind: "settings", url: "https://docs.grok.com/build/settings/reference" },
      { kind: "instructions", url: "https://docs.grok.com/build/features/project-rules" },
    ],
    signInNote: "cursorAccounts",
    defaultConfiguration: {},
  },
  github: {
    company: "github",
    docLinks: [
      { kind: "settings", url: "https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-config-dir-reference" },
      {
        kind: "instructions",
        url: "https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-custom-instructions",
      },
    ],
    defaultConfiguration: {},
  },
  opencode: {
    company: "opencode",
    docLinks: [
      { kind: "settings", url: "https://opencode.ai/docs/config" },
      { kind: "instructions", url: "https://opencode.ai/docs/rules/" },
    ],
    defaultConfiguration: { mode: "local" },
  },
  kiro: {
    company: "kiro",
    docLinks: [
      { kind: "settings", url: "https://kiro.dev/docs/reference/settings/" },
      { kind: "instructions", url: "https://kiro.dev/docs/steering/" },
    ],
    defaultConfiguration: {},
  },
  meta: {
    company: "meta",
    docLinks: [
      { kind: "settings", url: "https://dev.meta.ai/docs/muse-code/configuration" },
      { kind: "instructions", url: "https://dev.meta.ai/docs/muse-code/configuration" },
    ],
    defaultConfiguration: {},
  },
  pi: {
    company: "pi",
    docLinks: [
      { kind: "settings", url: "https://docs.pi.dev/latest/settings" },
      { kind: "instructions", url: "https://docs.pi.dev/latest/configuration" },
    ],
    defaultConfiguration: {},
  },
  acp: {
    company: "acp",
    docLinks: [],
    defaultConfiguration: {},
  },
};

/** The interface's record of `familyId`, or null for a family this build does not know. */
export function providerFamilyPresentation(familyId: ProviderFamilyId): ProviderFamilyPresentation | null {
  return isKnownProviderFamily(familyId) ? PROVIDER_FAMILIES[familyId] : null;
}

/** The official documentation of one kind of a family's user files, or null when Settings links to none. */
export function providerDocLink(familyId: ProviderFamilyId, kind: ProviderDocKind): string | null {
  return providerFamilyPresentation(familyId)?.docLinks.find((link) => link.kind === kind)?.url ?? null;
}

/** The connection settings a new configuration of `familyId` starts with. */
export function defaultProviderConfiguration(familyId: ProviderFamilyId): VersionedJson {
  return { schemaVersion: 1, value: structuredClone(providerFamilyPresentation(familyId)?.defaultConfiguration ?? {}) };
}

function isKnownProviderFamily(familyId: ProviderFamilyId): familyId is KnownProviderFamily {
  return Object.hasOwn(PROVIDER_FAMILIES, familyId);
}
