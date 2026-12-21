//! Whether a provider configuration may work for people other than its owner.
//!
//! On a subscription an agent works only when its owner prompts it. Work for another person
//! needs an API key of a vendor whose terms let the key holder serve other users. Each family
//! says in its [`AccountRule`] how that shows, and everything that cannot be told counts as a
//! subscription.
//!
//! The answer comes from the configuration and from what the CLI reports about itself. No
//! credential file is read. A driver whose CLI reports its account asks it again right before a
//! turn for another person, because a sign-in can change after the last status check.

use crate::family::provider_family;
use crate::models::*;
use std::collections::BTreeMap;

/// The variables that together carry one API key.
pub(crate) type KeyVariables = &'static [&'static str];

/// How a family shows that a configuration runs on an API key that may serve other people.
///
/// This is the one place that says whether a vendor's key counts, so a vendor whose terms change
/// is turned off here.
#[derive(Clone, Copy, Debug)]
pub(crate) enum AccountRule {
    /// No account of the vendor may serve other people: a key draws on a personal plan.
    OwnerOnly,
    /// Ganbaru knows nothing about the vendor behind the program.
    Unknown,
    /// A configured key is the one account a launch can use.
    ConfiguredKey {
        keys: &'static [KeyVariables],
        /// Variables that send the requests somewhere else or use another credential.
        overrides: &'static [&'static str],
    },
    /// The CLI keeps the key itself and reports which kind of account it uses.
    ReportedAccount,
    /// The program runs models of several vendors. The model's vendor decides.
    ModelVendor {
        vendors: &'static [ModelVendorKey],
        overrides: &'static [&'static str],
    },
}

/// The API key of one model vendor inside a program that runs models of several.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ModelVendorKey {
    /// The id of the vendor's own service, the first part of a model id such as `openai/gpt-5`.
    pub provider: &'static str,
    /// The variables that carry the key; any one is enough.
    pub variables: &'static [&'static str],
}

/// The model a run uses, as far as the caller knows it.
#[derive(Clone, Copy, Debug)]
enum RunModel<'a> {
    /// No run in particular: the question is whether some model may serve other people.
    Any,
    /// The `provider/model` id of the run, or `None` when it is not known.
    Run(Option<&'a str>),
}

/// Whether a configuration may serve other people with at least one of its models.
///
/// `reported` is the account the CLI named in its last check. Stored credentials count when
/// `configuration` carries a placeholder for them. A driver still checks every turn for another
/// person with the model of that turn.
pub fn account_use(
    configuration: &ProviderInstanceConfig,
    reported: Option<ProviderAuthSource>,
) -> ProviderAccountUse {
    provider_family(configuration.family_id.as_str()).map_or(
        ProviderAccountUse::Unknown,
        |family| {
            rule_answer(
                &family.account_rule,
                &configuration.environment,
                reported,
                RunModel::Any,
            )
        },
    )
}

/// Refuses a turn for another person unless the account and the model behind it may serve them.
///
/// `configuration` is the resolved one the session started with, `reported` the account the CLI
/// names now, and `model` the model of the turn.
///
/// # Errors
///
/// Returns [`ChatErrorCode::Permission`] for every answer except
/// [`ProviderAccountUse::ServesOthers`].
pub(crate) fn require_turn_serves_others(
    configuration: &ProviderInstanceConfig,
    reported: Option<ProviderAuthSource>,
    model: Option<&str>,
) -> ChatResult<()> {
    let answer = provider_family(configuration.family_id.as_str()).map_or(
        ProviderAccountUse::Unknown,
        |family| {
            rule_answer(
                &family.account_rule,
                &configuration.environment,
                reported,
                RunModel::Run(model),
            )
        },
    );
    if answer == ProviderAccountUse::ServesOthers {
        Ok(())
    } else {
        Err(owner_only_error())
    }
}

/// The `reason` detail of [`owner_only_error`], which the client explains in its own language.
pub const OWNER_ONLY_AGENT_REASON: &str = "owner_only_agent";

/// The refusal of work that another person asked for.
pub fn owner_only_error() -> ChatError {
    let mut error = ChatError::new(
        ChatErrorCode::Permission,
        "Only the owner can prompt this agent, because it does not run on an API key that may serve other people",
        true,
    );
    error.details = Some(Box::new(
        serde_json::json!({ "reason": OWNER_ONLY_AGENT_REASON }),
    ));
    error
}

fn rule_answer(
    rule: &AccountRule,
    environment: &BTreeMap<String, String>,
    reported: Option<ProviderAuthSource>,
    model: RunModel<'_>,
) -> ProviderAccountUse {
    match rule {
        AccountRule::OwnerOnly => ProviderAccountUse::OwnerOnly,
        AccountRule::Unknown => ProviderAccountUse::Unknown,
        AccountRule::ConfiguredKey { keys, overrides } => {
            if any_configured(environment, overrides) {
                return ProviderAccountUse::Unknown;
            }
            let keyed = keys.iter().any(|variables| {
                variables
                    .iter()
                    .all(|variable| is_configured(environment, variable))
            });
            if keyed {
                ProviderAccountUse::ServesOthers
            } else {
                ProviderAccountUse::Subscription
            }
        }
        AccountRule::ReportedAccount => match reported {
            Some(ProviderAuthSource::ApiKey) => ProviderAccountUse::ServesOthers,
            Some(ProviderAuthSource::AccountLogin) => ProviderAccountUse::Subscription,
            Some(ProviderAuthSource::CloudProject | ProviderAuthSource::ModelProvider) | None => {
                ProviderAccountUse::Unknown
            }
        },
        AccountRule::ModelVendor { vendors, overrides } => {
            if any_configured(environment, overrides) {
                return ProviderAccountUse::Unknown;
            }
            let keyed = vendors
                .iter()
                .filter(|vendor| match model {
                    RunModel::Any => true,
                    RunModel::Run(model) => model.and_then(model_provider) == Some(vendor.provider),
                })
                .any(|vendor| any_configured(environment, vendor.variables));
            if keyed {
                ProviderAccountUse::ServesOthers
            } else {
                ProviderAccountUse::Unknown
            }
        }
    }
}

/// The provider part of a `provider/model` id.
pub(crate) fn model_provider(model: &str) -> Option<&str> {
    model
        .split_once('/')
        .map(|(provider, _)| provider)
        .filter(|provider| !provider.is_empty())
}

fn any_configured(environment: &BTreeMap<String, String>, variables: &[&str]) -> bool {
    variables
        .iter()
        .any(|variable| is_configured(environment, variable))
}

/// Whether the environment of a launch carries a value for `variable`. Names match
/// case-insensitively only where the platform does.
fn is_configured(environment: &BTreeMap<String, String>, variable: &str) -> bool {
    environment.iter().any(|(name, value)| {
        let matches = if cfg!(windows) {
            name.eq_ignore_ascii_case(variable)
        } else {
            name == variable
        };
        matches && !value.trim().is_empty()
    })
}

#[cfg(test)]
mod tests;
