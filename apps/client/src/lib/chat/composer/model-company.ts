import type { NamedModel } from "$lib/chat/models/model-lines";
import { modelMaker } from "$lib/chat/models/model-lines";
import { providerFamilyPresentation } from "$lib/chat/provider-families";
import type { ProviderIconId } from "$lib/chat/provider-icons";

export type ModelCompanyId =
  | "openai"
  | "anthropic"
  | "google"
  | "xai"
  | "meta"
  | "mistral"
  | "deepseek"
  | "alibaba"
  | "moonshot"
  | "minimax"
  | "github"
  | "opencode"
  | "kiro"
  | "pi"
  | "acp";

export interface ModelCompanyIdentity {
  id: ModelCompanyId;
  name: string;
  iconFamilyId: ProviderIconId;
  order: number;
}

const COMPANIES: Record<ModelCompanyId, ModelCompanyIdentity> = {
  openai: { id: "openai", name: "OpenAI", iconFamilyId: "codex", order: 0 },
  anthropic: { id: "anthropic", name: "Anthropic", iconFamilyId: "claude", order: 1 },
  google: { id: "google", name: "Google", iconFamilyId: "google", order: 2 },
  xai: { id: "xai", name: "xAI", iconFamilyId: "grok", order: 3 },
  meta: { id: "meta", name: "Meta", iconFamilyId: "meta", order: 4 },
  mistral: { id: "mistral", name: "Mistral AI", iconFamilyId: "mistral", order: 5 },
  deepseek: { id: "deepseek", name: "DeepSeek", iconFamilyId: "deepseek", order: 6 },
  alibaba: { id: "alibaba", name: "Alibaba", iconFamilyId: "alibaba", order: 7 },
  moonshot: { id: "moonshot", name: "Moonshot AI", iconFamilyId: "moonshot", order: 8 },
  minimax: { id: "minimax", name: "MiniMax", iconFamilyId: "minimax", order: 9 },
  github: { id: "github", name: "GitHub", iconFamilyId: "github", order: 10 },
  opencode: { id: "opencode", name: "OpenCode", iconFamilyId: "opencode", order: 11 },
  kiro: { id: "kiro", name: "Kiro", iconFamilyId: "kiro", order: 12 },
  pi: { id: "pi", name: "Pi", iconFamilyId: "pi", order: 13 },
  acp: { id: "acp", name: "ACP", iconFamilyId: "acp", order: 14 },
};

/**
 * Resolves the company presented for a model while preserving its execution integration.
 *
 * @param familyId - Family of the installed execution integration.
 * @param model - Provider model when one is available.
 * @returns Stable company identity used to group the model picker.
 */
export function modelCompany(familyId: string, model: NamedModel | null): ModelCompanyIdentity {
  const maker = model ? modelMaker(familyId, model) : null;
  return maker && isModelCompanyId(maker.id) ? COMPANIES[maker.id] : integrationCompany(familyId);
}

function isModelCompanyId(id: string): id is ModelCompanyId {
  return Object.hasOwn(COMPANIES, id);
}

/** Resolves a model company from a stored model identity when no catalog row remains. */
export function modelCompanyForIdentity(
  familyId: string,
  identity: string | null,
): ModelCompanyIdentity {
  return modelCompany(familyId, identity ? { id: identity, displayName: "" } : null);
}

/**
 * Returns the default company represented by an execution integration.
 *
 * @param familyId - Execution integration family identifier.
 * @returns Default company identity for setup and provider-managed model states.
 */
export function integrationCompany(familyId: string): ModelCompanyIdentity {
  return COMPANIES[providerFamilyPresentation(familyId)?.company ?? "opencode"];
}
