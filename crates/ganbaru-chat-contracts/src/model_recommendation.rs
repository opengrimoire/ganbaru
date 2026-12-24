//! The model a provider catalog recommends when nothing names one: a new agent or a composer
//! without a remembered model.
//!
//! Provider defaults follow whatever was last chosen in the provider's own tool, so they are never
//! recommended. Each company's lines are preferred in the order the model line table gives, with
//! the balanced flagship first: Opus, then Mythos, Fable, Sonnet, and Haiku for Anthropic; Sol,
//! then Astra, Terra, and Luna for OpenAI; Neon, then Carbon and Helium for Google; Spark, then
//! Wonder and Ember for Meta; and the newest numbered Grok for xAI. Each line takes its newest
//! version, and plain variants win over fast, low-effort, or maximum-effort ones because they
//! balance cost and capability.

use crate::model_lines::{
    ModelCompany, company_by_id, company_index, company_version, model_company,
    recommended_line_rank, variant_counts,
};
use crate::models::{ModelAvailability, ModelId, ProviderModel};
use std::cmp::Reverse;

/// Model ids that route to whatever the provider decides instead of naming a model.
const ROUTE_IDS: &[&str] = &["default", "auto"];

/// The company a provider family runs natively, whose models a mixed catalog prefers first.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeCompany {
    Anthropic,
    OpenAi,
    Google,
    Xai,
    Meta,
    /// A provider that serves several companies without one of its own to prefer.
    None,
}

impl NativeCompany {
    fn company(self) -> Option<&'static ModelCompany> {
        company_by_id(match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::Google => "google",
            Self::Xai => "xai",
            Self::Meta => "meta",
            Self::None => return None,
        })
    }
}

/// The id of the model `models` recommends for a provider that natively runs `native` models,
/// or `None` when the catalog offers nothing selectable.
pub fn recommended_model_id(native: NativeCompany, models: &[ProviderModel]) -> Option<ModelId> {
    models
        .iter()
        .filter(|model| {
            matches!(
                model.availability,
                ModelAvailability::Available
                    | ModelAvailability::Stale
                    | ModelAvailability::Unknown
            ) && !ROUTE_IDS.contains(&model.id.as_str().to_ascii_lowercase().as_str())
        })
        .enumerate()
        .min_by_key(|(index, model)| rank(native, model, *index))
        .map(|(_, model)| model.id.clone())
}

type Rank = (usize, usize, Reverse<Vec<u64>>, usize, usize, usize);

fn rank(native: NativeCompany, model: &ProviderModel, index: usize) -> Rank {
    let native = native.company();
    let company = model_company(native, model.id.as_str(), &model.display_name)
        .filter(|company| company.has_lines());
    let (variants, extra) = variant_counts(model);
    match company {
        Some(company) => (
            if native.is_some_and(|native| native.id == company.id) {
                0
            } else {
                company_index(company) + 1
            },
            recommended_line_rank(company, model),
            Reverse(company_version(company, model)),
            variants,
            extra,
            index,
        ),
        // Unknown companies keep the provider's order, since their versions say nothing comparable.
        None => (usize::MAX, 0, Reverse(Vec::new()), variants, extra, index),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ModelAvailability;

    fn model(id: &str, name: &str) -> ProviderModel {
        ProviderModel {
            id: ModelId::new(id.to_string()).unwrap(),
            display_name: name.to_string(),
            description: None,
            context_limit: None,
            availability: ModelAvailability::Available,
            capabilities: Vec::new(),
            options: Vec::new(),
        }
    }

    fn recommended(native: NativeCompany, models: &[ProviderModel]) -> Option<String> {
        recommended_model_id(native, models).map(|id| id.as_str().to_string())
    }

    #[test]
    fn claude_recommends_the_newest_opus_over_fable_and_the_default_route() {
        let models = [
            model("default", "Default (recommended)"),
            model("fable", "Fable 5.2"),
            model("claude-opus-5", "Opus 5"),
            model("opus", "Opus 5.5"),
            model("sonnet", "Sonnet 5.5"),
            model("haiku", "Haiku 5.5"),
        ];
        assert_eq!(
            recommended(NativeCompany::Anthropic, &models).as_deref(),
            Some("opus")
        );
    }

    #[test]
    fn claude_falls_back_from_the_strongest_remaining_tier_down() {
        let fable = [
            model("haiku", "Haiku 5.5"),
            model("fable", "Fable 5.2"),
            model("sonnet", "Sonnet 5.5"),
        ];
        assert_eq!(
            recommended(NativeCompany::Anthropic, &fable).as_deref(),
            Some("fable")
        );
        let sonnet = [model("haiku", "Haiku 5.5"), model("sonnet", "Sonnet 5.5")];
        assert_eq!(
            recommended(NativeCompany::Anthropic, &sonnet).as_deref(),
            Some("sonnet")
        );
    }

    #[test]
    fn codex_recommends_the_newest_sol_then_astra() {
        let models = [
            model("gpt-5.6-luna", "GPT-5.6-Luna"),
            model("gpt-5.6-astra", "GPT-5.6-Astra"),
            model("gpt-5.5-sol", "GPT-5.5-Sol"),
            model("gpt-5.6-sol", "GPT-5.6-Sol"),
            model("gpt-5.6-terra", "GPT-5.6-Terra"),
        ];
        assert_eq!(
            recommended(NativeCompany::OpenAi, &models).as_deref(),
            Some("gpt-5.6-sol")
        );
        assert_eq!(
            recommended(NativeCompany::OpenAi, &models[..3]).as_deref(),
            Some("gpt-5.5-sol")
        );
        assert_eq!(
            recommended(NativeCompany::OpenAi, &models[..2]).as_deref(),
            Some("gpt-5.6-astra")
        );
    }

    #[test]
    fn a_mixed_catalog_prefers_the_balanced_anthropic_variant_and_never_auto() {
        let models = [
            model("auto", "Auto"),
            model("composer-2.5", "Composer 2.5"),
            model("gpt-5.6-sol-high", "GPT-5.6 Sol 1M High"),
            model("claude-opus-5-5-low", "Claude Opus 5.5 1M Low"),
            model("claude-opus-5-5-medium", "Claude Opus 5.5 1M"),
            model("claude-opus-5-5-medium-fast", "Claude Opus 5.5 1M Fast"),
            model("claude-opus-5-5-max", "Claude Opus 5.5 1M Max"),
            model("claude-opus-5-high", "Claude Opus 5 1M"),
        ];
        assert_eq!(
            recommended(NativeCompany::None, &models).as_deref(),
            Some("claude-opus-5-5-medium")
        );
        assert_eq!(
            recommended(NativeCompany::None, &models[..3]).as_deref(),
            Some("gpt-5.6-sol-high")
        );
        assert_eq!(
            recommended(NativeCompany::None, &models[..2]).as_deref(),
            Some("composer-2.5")
        );
    }

    #[test]
    fn grok_prefers_its_newest_native_model() {
        let models = [
            model("claude-opus-5-5", "Claude Opus 5.5"),
            model("grok-4.6", "Grok 4.6"),
            model("grok-4.7", "Grok 4.7"),
        ];
        assert_eq!(
            recommended(NativeCompany::Xai, &models).as_deref(),
            Some("grok-4.7")
        );
    }

    #[test]
    fn google_and_meta_prefer_their_balanced_line_over_the_catalog_order() {
        let google = [
            model("gemini-3.8-flash", "Gemini 3.8 Flash"),
            model("gemini-helium", "Gemini Helium"),
            model("gemini-4-carbon", "Gemini 4 Carbon"),
            model("gemini-4-neon", "Gemini 4 Neon"),
            model("claude-opus-5-5", "Claude Opus 5.5"),
        ];
        assert_eq!(
            recommended(NativeCompany::Google, &google).as_deref(),
            Some("gemini-4-neon")
        );
        assert_eq!(
            recommended(NativeCompany::Google, &google[..1]).as_deref(),
            Some("gemini-3.8-flash")
        );
        let meta = [
            model("muse-wonder-1.0", "Muse Wonder"),
            model("muse-ember-1.1", "Muse Ember 1.1"),
            model("muse-spark-1.3", "Muse Spark 1.3"),
        ];
        assert_eq!(
            recommended(NativeCompany::Meta, &meta).as_deref(),
            Some("muse-spark-1.3")
        );
    }

    #[test]
    fn skips_unusable_models() {
        let mut unavailable = model("opus", "Opus 5.5");
        unavailable.availability = ModelAvailability::Unavailable;
        let models = [unavailable, model("sonnet", "Sonnet 5.5")];
        assert_eq!(
            recommended(NativeCompany::Anthropic, &models).as_deref(),
            Some("sonnet")
        );
        assert_eq!(
            recommended(NativeCompany::Anthropic, &[model("default", "Default")]),
            None
        );
    }
}
