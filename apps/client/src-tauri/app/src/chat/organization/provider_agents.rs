//! The built-in agents of each provider family, and what each family's provider does on this
//! device.
//!
//! Every device that detects a provider family creates the built-in agent of each model line the
//! family offers, such as Opus, and the agent of each model its catalog offers, such as Opus 5.5,
//! under ids derived from the family and the line or model, so devices converge on the same
//! agents. Which provider installation runs an agent is a device-local choice made
//! here.

use super::common::new_id;
use super::reads::LocalProviderInstances;
use super::workflow::{insert_policy_revision, parse_model_selection};
use super::{identifier_error, now_timestamp, persistence_error};
use crate::chat::context::ChatStore;
use crate::chat::device_state::read_active_device_scope;
use crate::chat::settings::credential_shape;
use crate::chat::settings_commands::ProviderInstanceRead;
use ganbaru_chat::coordination::contracts::ChatAgentPolicyInput;
use ganbaru_chat::derived_keys::{catalog_agent_id, line_agent_id};
use ganbaru_chat::provider_status::ProviderStatusContent;
use ganbaru_chat_contracts::model_lines::{
    agent_model_name, is_line_alias, is_model_line, line_display_name, line_starts_off,
    model_upstream, offered_lines, upstream_agent_model_name,
};
use ganbaru_chat_contracts::models::*;
use ganbaru_chat_contracts::provider_names::provider_agent_suffix;
use ganbaru_chat_providers::ProviderDriverRegistry;
use ganbaru_chat_providers::account_use::account_use;
use sqlx::{Sqlite, SqlitePool, Transaction};
use std::collections::BTreeMap;

/// The provider installation that runs one family's agent on this device.
#[derive(Clone, Debug)]
pub(crate) struct DeviceProvider {
    pub(crate) instance_id: ProviderInstanceId,
    /// What the provider enforces here, or no support when it cannot start.
    pub(crate) support: ProviderAuthoritySupport,
    /// Whether the provider can start here: enabled, located, and approved on this device.
    pub(crate) ready: bool,
    /// Whom the provider's account may work for, as its last check left it.
    pub(crate) account_use: ProviderAccountUse,
}

/// The provider of each family configured on this device.
#[derive(Clone, Debug, Default)]
pub(crate) struct DeviceProviders {
    by_family: BTreeMap<String, DeviceProvider>,
    /// What the family's catalog offers its built-in agents on this device.
    catalogs: BTreeMap<String, FamilyCatalog>,
    /// Whether this device's Chat settings could not be read, so nothing is known about its
    /// providers.
    unreadable: bool,
}

impl DeviceProviders {
    /// Reads the providers of this device from its Chat settings.
    pub(crate) fn read(store: &ChatStore) -> ChatResult<Self> {
        let mut by_family = BTreeMap::new();
        let mut catalogs = BTreeMap::new();
        for (family, read) in selected_instance_reads(store)? {
            let instance_id = read.configuration.instance_id.clone();
            let models = read
                .model_catalog
                .as_ref()
                .map(|catalog| catalog.models.as_slice())
                .unwrap_or_default();
            catalogs.insert(family.clone(), family_catalog_of(&family, models));
            let driver = store.drivers().create_driver(read.configuration.clone());
            let ready = ready_to_start(&read, driver.is_ok());
            let account_use = configured_account_use(&read);
            let support = match driver {
                Ok(driver) if ready => driver.authority_support(),
                _ => ProviderAuthoritySupport::default(),
            };
            by_family.insert(
                family,
                DeviceProvider {
                    instance_id,
                    support,
                    ready,
                    account_use,
                },
            );
        }
        Ok(Self {
            by_family,
            catalogs,
            unreadable: false,
        })
    }

    /// What this device shares with its enrolled devices about each provider family it has
    /// configured: whether it can start the family's work here, with the catalog and the plan
    /// limits it last saw, reduced to their shared canonical form.
    pub(crate) fn read_shared_statuses(
        store: &ChatStore,
    ) -> ChatResult<BTreeMap<String, ProviderStatusContent>> {
        Ok(selected_instance_reads(store)?
            .into_iter()
            .map(|(family, read)| {
                let driver_created = store
                    .drivers()
                    .create_driver(read.configuration.clone())
                    .is_ok();
                let content = ProviderStatusContent::new(
                    ready_to_start(&read, driver_created),
                    read.model_catalog.as_ref(),
                    read.usage_limits
                        .as_ref()
                        .map(|limits| (&limits.status, &limits.observed_at)),
                );
                (family, content)
            })
            .collect())
    }

    /// Providers of this device built from `entries`, for tests that need no Chat settings.
    #[cfg(test)]
    pub(crate) fn from_entries(
        entries: impl IntoIterator<Item = (String, DeviceProvider)>,
    ) -> Self {
        Self {
            by_family: entries.into_iter().collect(),
            ..Self::default()
        }
    }

    /// The provider of `family` on this device, if one is configured.
    pub(crate) fn get(&self, family: &str) -> Option<&DeviceProvider> {
        self.by_family.get(family)
    }

    /// Whether agents of `family` refuse work another person asks for on this device: the
    /// family is not configured here, or its account may not serve other people. Settings that
    /// cannot be read refuse nothing, since no agent works here until they can.
    pub(crate) fn refuses_other_people(&self, family: &str) -> bool {
        !self.unreadable
            && self
                .get(family)
                .is_none_or(|provider| provider.account_use != ProviderAccountUse::ServesOthers)
    }

    /// The families configured on this device that refuse work another person asks for.
    pub(crate) fn owner_only_families(&self) -> Vec<String> {
        self.by_family
            .keys()
            .filter(|family| self.refuses_other_people(family))
            .cloned()
            .collect()
    }

    /// What the provider of `family` enforces here; no support when it is absent or not ready,
    /// so the agent cannot work on this device.
    pub(crate) fn support(&self, family: &str) -> ProviderAuthoritySupport {
        self.get(family)
            .filter(|provider| provider.ready)
            .map(|provider| provider.support)
            .unwrap_or_default()
    }

    /// The provider instance of each configured family.
    pub(crate) fn local_instances(&self) -> LocalProviderInstances {
        self.by_family
            .iter()
            .map(|(family, provider)| (family.clone(), provider.instance_id.clone()))
            .collect()
    }
}

/// The providers of this device, or none when its Chat settings cannot be read, so no agent
/// works here until they can.
pub(crate) fn read_device_providers(store: &ChatStore) -> DeviceProviders {
    DeviceProviders::read(store).unwrap_or_else(|error| {
        eprintln!("Chat could not read this device's providers: {error}");
        DeviceProviders {
            unreadable: true,
            ..DeviceProviders::default()
        }
    })
}

/// Whom the account of `read` may work for, from its configuration and its last check.
pub(crate) fn configured_account_use(read: &ProviderInstanceRead) -> ProviderAccountUse {
    account_use(
        &credential_shape(&read.configuration),
        read.last_probe.as_ref().and_then(|probe| probe.auth_source),
    )
}

/// Whether agent `agent_id` refuses work another person asks for on this device, as
/// [`DeviceProviders::refuses_other_people`] answers for its family.
pub(super) async fn agent_refuses_other_people(
    conn: &mut sqlx::SqliteConnection,
    agent_id: &str,
    providers: &DeviceProviders,
) -> ChatResult<bool> {
    let family: Option<String> =
        sqlx::query_scalar("SELECT provider_family_id FROM chat_agents WHERE participant_id = ?")
            .bind(agent_id)
            .fetch_optional(conn)
            .await
            .map_err(persistence_error)?;
    Ok(family.is_some_and(|family| providers.refuses_other_people(&family)))
}

/// The settings read of the instance that runs each enabled provider family on this device.
fn selected_instance_reads(
    store: &ChatStore,
) -> ChatResult<BTreeMap<String, ProviderInstanceRead>> {
    let config = crate::chat::configuration::read_chat_config(store)?;
    let scope =
        read_active_device_scope(store).map_err(crate::chat::settings::device_state_error)?;
    let mut candidates: BTreeMap<String, Vec<ProviderInstanceId>> = BTreeMap::new();
    for provider in config.providers.iter().filter(|provider| provider.enabled) {
        candidates
            .entry(provider.family_id.as_str().to_string())
            .or_default()
            .push(provider.instance_id.clone());
    }
    let mut reads = BTreeMap::new();
    for (family, instances) in candidates {
        let Some(instance_id) = select_local_instance(&family, &instances) else {
            continue;
        };
        let Some(portable) = config
            .providers
            .iter()
            .find(|provider| provider.instance_id == instance_id)
        else {
            continue;
        };
        let read =
            crate::chat::settings::provider_instance_read(portable, &scope.provider_instances);
        reads.insert(family, read);
    }
    Ok(reads)
}

/// Whether the provider of `read` can start here: its driver builds, it is located, and its
/// runtime needs no approval on this device.
fn ready_to_start(read: &ProviderInstanceRead, driver_created: bool) -> bool {
    driver_created
        && !read.configuration.executable.trim().is_empty()
        && read.runtime_review.is_empty()
}

/// Picks the instance that runs `family` on this device: the instance whose id is the family
/// itself, which automatic setup creates, else the lowest id, so the choice is stable.
pub(crate) fn select_local_instance(
    family: &str,
    instances: &[ProviderInstanceId],
) -> Option<ProviderInstanceId> {
    instances
        .iter()
        .find(|instance| instance.as_str() == family)
        .or_else(|| {
            instances
                .iter()
                .min_by(|left, right| left.as_str().cmp(right.as_str()))
        })
        .cloned()
}

/// Creates the built-in agents of each provider family configured on this device that the vault
/// lacks.
pub(crate) async fn ensure_device_provider_agents(
    pool: &SqlitePool,
    providers: &DeviceProviders,
) -> ChatResult<()> {
    let families: BTreeMap<String, FamilyCatalog> = providers
        .by_family
        .keys()
        .map(|family| {
            let catalog = providers
                .catalogs
                .get(family)
                .cloned()
                .unwrap_or_else(|| family_catalog_of(family, &[]));
            (family.clone(), catalog)
        })
        .collect();
    ensure_provider_agents(pool, &families).await
}

/// What one family's model catalog on this device offers its built-in agents.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FamilyCatalog {
    /// The agent of each model the catalog offers.
    pub(crate) agents: Vec<CatalogAgent>,
    /// The model lines of the family that get a built-in agent.
    pub(crate) lines: Vec<&'static str>,
}

/// What the catalog `models` of the provider family `family` offers its built-in agents.
pub(crate) fn family_catalog_of(family: &str, models: &[ProviderModel]) -> FamilyCatalog {
    FamilyCatalog {
        agents: catalog_agents_of(family, models),
        lines: offered_lines(family, models),
    }
}

/// The agent one catalog model gets: the model it always runs, the name it is tagged by, and
/// the options it starts with.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CatalogAgent {
    pub(crate) model_id: ModelId,
    pub(crate) display_name: String,
    pub(crate) model_options: Vec<ModelOptionSelection>,
    /// Whether the agent starts turned off.
    pub(crate) archived: bool,
}

/// The agent of each model in `models`, the catalog of `family`, that can run: every model but
/// those a line's agent already stands for, such as the `opus` alias, and those the provider
/// reports unavailable. Each starts turned off, since the line agents, which follow the newest
/// model, are the ones most channels want; a person turns on the versions they need. Models the
/// provider serves itself come first, so they get the plain name when an upstream provider offers
/// the same model.
pub(crate) fn catalog_agents_of(family: &str, models: &[ProviderModel]) -> Vec<CatalogAgent> {
    let mut agents: Vec<CatalogAgent> = models
        .iter()
        .filter(|model| {
            !is_line_alias(family, model.id.as_str(), &model.display_name)
                && !matches!(
                    model.availability,
                    ModelAvailability::Unavailable | ModelAvailability::Deprecated
                )
        })
        .filter_map(|model| {
            let display_name = agent_model_name(family, model.id.as_str(), &model.display_name);
            (!display_name.is_empty() && !display_name.contains('@')).then(|| CatalogAgent {
                model_id: model.id.clone(),
                display_name,
                model_options: default_effort(&model.options).into_iter().collect(),
                archived: true,
            })
        })
        .collect();
    agents.sort_by_key(|agent| {
        model_upstream(agent.model_id.as_str()).is_some_and(|upstream| upstream != family)
    });
    agents
}

/// The effort a new agent of a model starts with: `medium` when the model offers it, else its
/// highest effort, or nothing when the model has no effort option.
pub(crate) fn default_effort(options: &[ModelOptionDefinition]) -> Option<ModelOptionSelection> {
    options.iter().find_map(|definition| {
        let ModelOptionDefinition::Choice {
            key,
            label,
            options,
            ..
        } = definition
        else {
            return None;
        };
        let identity = format!("{key} {label}").to_lowercase();
        if !identity.contains("effort") && !identity.contains("reasoning") {
            return None;
        }
        let choice = options
            .iter()
            .find(|option| option.value.eq_ignore_ascii_case("medium"))
            .or_else(|| options.last())?;
        Some(ModelOptionSelection {
            key: key.clone(),
            value: ModelOptionValue::Choice(choice.value.clone()),
        })
    })
}

/// Creates, for each family of `families`, the built-in agent of each model line its catalog
/// offers, such as Opus or Sol, under the id derived from the family and line, and the agent of
/// each of its catalog models, such as Opus 5.5, under the id derived from the family and model.
/// A catalog agent always runs its model and starts with its effort. When another agent already
/// holds its name it is named with its upstream provider, or skipped when that is taken too, so
/// each `@` mention names one agent. An existing agent, archived or not, only takes the current
/// form of its name, so running it again changes nothing and two devices that detect one family
/// write the same agents.
pub(crate) async fn ensure_provider_agents(
    pool: &SqlitePool,
    families: &BTreeMap<String, FamilyCatalog>,
) -> ChatResult<()> {
    if families.is_empty() {
        return Ok(());
    }
    let now = now_timestamp()?;
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    for (family, catalog) in families {
        rename_catalog_agents(&mut transaction, family, &now).await?;
        for line in &catalog.lines {
            insert_line_agent(&mut transaction, family, line, &now).await?;
        }
        for agent in &catalog.agents {
            insert_catalog_agent(&mut transaction, family, agent, &now).await?;
        }
    }
    transaction.commit().await.map_err(persistence_error)
}

fn invalid_family<E>(_: E) -> ChatError {
    ChatError::validation("providerFamilyId", "The provider family is not valid")
}

/// Whether an agent other than `agent_id` holds `name`, ignoring case.
async fn agent_name_taken(
    transaction: &mut Transaction<'_, Sqlite>,
    name: &str,
    agent_id: &str,
) -> ChatResult<bool> {
    let taken: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM chat_participants
         WHERE participant_kind = 'ai_agent' AND lower(display_name) = lower(?) AND id <> ?",
    )
    .bind(name)
    .bind(agent_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    Ok(taken.is_some())
}

/// Gives each stored catalog agent of `family` the current form of its name, unless another agent
/// holds it. The name comes only from the stored name and model, so every device writes the same
/// one. Agents a person named are left alone.
async fn rename_catalog_agents(
    transaction: &mut Transaction<'_, Sqlite>,
    family: &str,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    let agents: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT participant.id, participant.display_name, policy.model_selection_data
         FROM chat_agents agent
         JOIN chat_participants participant ON participant.id = agent.participant_id
         JOIN chat_agent_policy_revisions policy
           ON policy.id = agent.current_policy_revision_id
          AND policy.agent_id = agent.participant_id
         WHERE agent.provider_family_id = ?
         ORDER BY participant.id",
    )
    .bind(family)
    .fetch_all(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    for (agent_id, stored, model_selection) in agents {
        let Some(model_id) = parse_model_selection(model_selection)?.model_id else {
            continue;
        };
        if catalog_agent_id(family, model_id.as_str()).map_err(invalid_family)? != agent_id {
            continue;
        }
        let name = agent_model_name(family, model_id.as_str(), &stored);
        if name == stored
            || name.is_empty()
            || agent_name_taken(transaction, &name, &agent_id).await?
        {
            continue;
        }
        sqlx::query("UPDATE chat_participants SET display_name = ?, updated_at = ? WHERE id = ?")
            .bind(&name)
            .bind(now.as_str())
            .bind(&agent_id)
            .execute(&mut **transaction)
            .await
            .map_err(persistence_error)?;
    }
    Ok(())
}

/// Inserts the agent of the model line `line` of `family` unless the vault has it, turned off when
/// the line starts so. A line whose name a person's agent already holds is named with its provider.
async fn insert_line_agent(
    transaction: &mut Transaction<'_, Sqlite>,
    family: &str,
    line: &str,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    let agent_id = line_agent_id(family, line).map_err(invalid_family)?;
    let mut display_name = line_display_name(line);
    if agent_name_taken(transaction, &display_name, &agent_id).await?
        && let Some(suffix) = provider_agent_suffix(family)
    {
        display_name = format!("{display_name} {suffix}");
    }
    if insert_agent(transaction, &agent_id, family, &display_name, now).await?
        && line_starts_off(family, line)
    {
        archive_agent(transaction, &agent_id, now).await?;
    }
    Ok(())
}

async fn archive_agent(
    transaction: &mut Transaction<'_, Sqlite>,
    agent_id: &str,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    sqlx::query("UPDATE chat_participants SET archived_at = ?, updated_at = ? WHERE id = ?")
        .bind(now.as_str())
        .bind(now.as_str())
        .bind(agent_id)
        .execute(&mut **transaction)
        .await
        .map_err(persistence_error)?;
    Ok(())
}

/// Inserts the agent of the catalog model `agent` of `family` with its model as policy, turned off
/// when `agent` starts archived, unless the vault has it or no name is free for it.
async fn insert_catalog_agent(
    transaction: &mut Transaction<'_, Sqlite>,
    family: &str,
    agent: &CatalogAgent,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    let model_id = agent.model_id.as_str();
    let agent_id = &catalog_agent_id(family, model_id).map_err(invalid_family)?;
    let mut display_name = agent.display_name.clone();
    if agent_name_taken(transaction, &display_name, agent_id).await? {
        let Some(name) = upstream_agent_model_name(family, model_id, &display_name) else {
            return Ok(());
        };
        if agent_name_taken(transaction, &name, agent_id).await? {
            return Ok(());
        }
        display_name = name;
    }
    if !insert_agent(transaction, agent_id, family, &display_name, now).await? {
        return Ok(());
    }
    let participant_id = ChatParticipantId::new(agent_id).map_err(identifier_error)?;
    let policy = ChatAgentPolicyInput {
        provider_managed_model: false,
        model_id: Some(agent.model_id.clone()),
        model_options: agent.model_options.clone(),
        provider_options: VersionedJson {
            schema_version: 1,
            value: serde_json::json!({}),
        },
        interaction_mode: InteractionMode::Build,
    };
    insert_policy_revision(transaction, &participant_id, &policy, now).await?;
    if agent.archived {
        archive_agent(transaction, agent_id, now).await?;
    }
    Ok(())
}

/// The longest name, in characters, a person can give an agent.
const MAX_AGENT_NAME_CHARACTERS: usize = 32;

/// The name a person gave a new agent, trimmed, or a validation error when it is empty, too long,
/// or holds characters that would break an `@` mention: whitespace, `@`, or control characters.
pub(super) fn validate_agent_name(display_name: &str) -> ChatResult<&str> {
    let name = display_name.trim();
    let invalid = |message: &str| ChatError::validation("displayName", message);
    if name.is_empty() {
        return Err(invalid("Name the agent"));
    }
    if name.chars().count() > MAX_AGENT_NAME_CHARACTERS {
        return Err(invalid("The agent name is too long"));
    }
    if name
        .chars()
        .any(|character| character.is_whitespace() || character.is_control() || character == '@')
    {
        return Err(invalid("The agent name cannot hold spaces or @"));
    }
    Ok(name)
}

/// Creates an agent of `family` named `display_name` that runs `policy`, under a random id, and
/// returns its id. The name must differ, ignoring case, from every agent's name, archived ones
/// included, from every built-in model line, and from every provider family, so each `@` mention names
/// one agent.
pub(super) async fn create_custom_agent(
    pool: &SqlitePool,
    family: &ProviderFamilyId,
    display_name: &str,
    policy: &ChatAgentPolicyInput,
) -> ChatResult<ChatParticipantId> {
    let name = validate_agent_name(display_name)?;
    if is_reserved_agent_name(name) {
        return Err(name_taken());
    }
    let now = now_timestamp()?;
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let taken: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM chat_participants
         WHERE participant_kind = 'ai_agent' AND lower(display_name) = lower(?)",
    )
    .bind(name)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if taken.is_some() {
        return Err(name_taken());
    }
    let agent_id = ChatParticipantId::new(new_id("agent")?).map_err(identifier_error)?;
    insert_agent(
        &mut transaction,
        agent_id.as_str(),
        family.as_str(),
        name,
        &now,
    )
    .await?;
    insert_policy_revision(&mut transaction, &agent_id, policy, &now).await?;
    transaction.commit().await.map_err(persistence_error)?;
    Ok(agent_id)
}

/// Whether `name` belongs, ignoring case, to a built-in model line or to a provider family, by id or
/// display name, so a named agent is never mistaken for a whole provider.
fn is_reserved_agent_name(name: &str) -> bool {
    is_model_line(name)
        || ProviderDriverRegistry.list_metadata().iter().any(|family| {
            family.display_name.eq_ignore_ascii_case(name)
                || family.family_id.as_str().eq_ignore_ascii_case(name)
        })
}

fn name_taken() -> ChatError {
    ChatError::validation("displayName", "Another agent already has this name")
}

/// Inserts the agent `agent_id` of `family` named `display_name` unless the vault has it, and
/// returns whether it did.
pub(super) async fn insert_agent(
    transaction: &mut Transaction<'_, Sqlite>,
    agent_id: &str,
    family: &str,
    display_name: &str,
    now: &UtcTimestamp,
) -> ChatResult<bool> {
    let inserted = sqlx::query(
        "INSERT INTO chat_participants
            (id, participant_kind, display_name, created_at, updated_at)
         VALUES (?, 'ai_agent', ?, ?, ?)
         ON CONFLICT DO NOTHING",
    )
    .bind(agent_id)
    .bind(display_name)
    .bind(now.as_str())
    .bind(now.as_str())
    .execute(&mut **transaction)
    .await
    .map_err(persistence_error)?
    .rows_affected()
        > 0;
    sqlx::query(
        "INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
         SELECT ?1, ?2, ?3, ?3
         WHERE EXISTS (
             SELECT 1 FROM chat_participants
             WHERE id = ?1 AND participant_kind = 'ai_agent'
         )
         ON CONFLICT DO NOTHING",
    )
    .bind(agent_id)
    .bind(family)
    .bind(now.as_str())
    .execute(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    Ok(inserted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(id: &str) -> ProviderInstanceId {
        ProviderInstanceId::new(id.to_string()).expect("instance id")
    }

    #[test]
    fn the_instance_named_after_the_family_runs_its_agent() {
        let instances = [
            instance("codex-work"),
            instance("codex"),
            instance("a-codex"),
        ];
        assert_eq!(
            select_local_instance("codex", &instances),
            Some(instance("codex"))
        );
    }

    #[test]
    fn the_lowest_instance_id_runs_the_agent_without_a_family_instance() {
        let instances = [instance("codex-work"), instance("codex-home")];
        assert_eq!(
            select_local_instance("codex", &instances),
            Some(instance("codex-home"))
        );
        assert_eq!(select_local_instance("codex", &[]), None);
    }

    #[test]
    fn a_provider_that_is_not_ready_supports_nothing() {
        let support = ProviderAuthoritySupport {
            isolated_conversation: true,
            writable_root: true,
            ..ProviderAuthoritySupport::default()
        };
        let providers = DeviceProviders::from_entries([
            (
                "codex".to_string(),
                DeviceProvider {
                    instance_id: instance("codex"),
                    support,
                    ready: true,
                    account_use: ProviderAccountUse::ServesOthers,
                },
            ),
            (
                "claude".to_string(),
                DeviceProvider {
                    instance_id: instance("claude"),
                    support,
                    ready: false,
                    account_use: ProviderAccountUse::Subscription,
                },
            ),
        ]);
        assert_eq!(providers.support("codex"), support);
        assert_eq!(
            providers.support("claude"),
            ProviderAuthoritySupport::default()
        );
        assert_eq!(
            providers.support("grok"),
            ProviderAuthoritySupport::default()
        );
        assert!(
            providers
                .get("codex")
                .is_some_and(|provider| provider.ready)
        );
        assert!(
            !providers
                .get("claude")
                .is_some_and(|provider| provider.ready)
        );
        assert_eq!(providers.local_instances().len(), 2);
    }

    #[test]
    fn only_an_account_that_serves_others_takes_work_of_another_person() {
        let provider = |name: &str, account_use| {
            (
                name.to_string(),
                DeviceProvider {
                    instance_id: instance(name),
                    support: ProviderAuthoritySupport::default(),
                    ready: true,
                    account_use,
                },
            )
        };
        let providers = DeviceProviders::from_entries([
            provider("codex", ProviderAccountUse::ServesOthers),
            provider("claude", ProviderAccountUse::Subscription),
            provider("kiro", ProviderAccountUse::OwnerOnly),
            provider("acp", ProviderAccountUse::Unknown),
        ]);
        assert!(!providers.refuses_other_people("codex"));
        assert!(
            providers.refuses_other_people("grok"),
            "a family this device does not have configured serves nobody"
        );
        assert_eq!(providers.owner_only_families(), ["acp", "claude", "kiro"]);

        let unreadable = DeviceProviders {
            unreadable: true,
            ..DeviceProviders::default()
        };
        assert!(
            !unreadable.refuses_other_people("codex"),
            "settings that cannot be read say nothing about an account"
        );
        assert!(unreadable.owner_only_families().is_empty());
    }

    fn policy(model: &str) -> ChatAgentPolicyInput {
        ChatAgentPolicyInput {
            provider_managed_model: false,
            model_id: Some(ModelId::new(model).unwrap()),
            model_options: Vec::new(),
            provider_options: VersionedJson {
                schema_version: 1,
                value: serde_json::json!({}),
            },
            interaction_mode: InteractionMode::Build,
        }
    }

    #[test]
    fn a_named_agent_keeps_its_model_and_a_name_no_other_agent_or_line_holds() {
        tokio::runtime::Runtime::new()
            .expect("start a runtime")
            .block_on(async {
                let pool = super::super::tests::migrated_pool().await;
                ensure_provider_agents(&pool, &family("claude", Vec::new()))
                    .await
                    .unwrap();
                let claude = ProviderFamilyId::new("claude").unwrap();

                let reviewer = create_custom_agent(&pool, &claude, " Reviewer ", &policy("sonnet"))
                    .await
                    .unwrap();
                let read = super::super::reads::read_agent(
                    &pool,
                    &reviewer,
                    &LocalProviderInstances::new(),
                )
                .await
                .unwrap();
                assert_eq!(read.participant.display_name, "Reviewer");
                assert_eq!(read.agent_kind, ChatAgentKind::Custom);
                assert_eq!(
                    read.latest_policy.and_then(|policy| policy.model_id),
                    Some(ModelId::new("sonnet").unwrap())
                );

                for taken in [
                    "reviewer",
                    "CLAUDE",
                    "Opus",
                    "sol",
                    "xAI",
                    "opencode",
                    "two words",
                    "@me",
                    "",
                ] {
                    let error = create_custom_agent(&pool, &claude, taken, &policy("sonnet"))
                        .await
                        .unwrap_err();
                    assert_eq!(error.code, ChatErrorCode::Validation, "{taken}");
                }
            });
    }

    fn family(name: &str, agents: Vec<CatalogAgent>) -> BTreeMap<String, FamilyCatalog> {
        BTreeMap::from([(
            name.to_string(),
            FamilyCatalog {
                agents,
                lines: offered_lines(name, &[]),
            },
        )])
    }

    #[test]
    fn a_line_gets_its_agent_where_the_catalog_offers_it() {
        tokio::runtime::Runtime::new()
            .expect("start a runtime")
            .block_on(async {
                let pool = super::super::tests::migrated_pool().await;
                ensure(&pool, "claude", &[]).await;
                assert_eq!(
                    agent_names(&pool, "claude").await,
                    ["Fable", "Haiku", "Opus", "Sonnet"],
                    "before a catalog loads, only what every account can run"
                );

                let with = [catalog_model("claude-mythos-1", "Mythos 1")];
                ensure(&pool, "claude", &with).await;
                assert_eq!(
                    agent_names(&pool, "claude").await,
                    [
                        "Fable",
                        "Haiku",
                        "Mythos",
                        "Mythos 1 (off)",
                        "Opus",
                        "Sonnet"
                    ]
                );

                ensure(&pool, "google", &[]).await;
                assert!(agent_names(&pool, "google").await.is_empty());
                let google = [
                    catalog_model("gemini-4-neon", "Gemini 4 Neon"),
                    catalog_model("gemini-helium", "Gemini Helium"),
                    catalog_model("gemini-4-hydrogen", "Gemini 4 Hydrogen"),
                    catalog_model("gemini-5-krypton", "Gemini 5 Krypton"),
                    catalog_model("gemini-3.8-flash", "Gemini 3.8 Flash"),
                ];
                ensure(&pool, "google", &google).await;
                assert_eq!(
                    agent_names(&pool, "google").await,
                    [
                        "Gemini 3.8 Flash (off)",
                        "Helium",
                        "Hydrogen (off)",
                        "Hydrogen 4 (off)",
                        "Krypton",
                        "Krypton 5 (off)",
                        "Neon",
                        "Neon 4 (off)",
                    ]
                );
            });
    }

    #[test]
    fn a_model_several_providers_offer_gets_one_name_in_each() {
        tokio::runtime::Runtime::new()
            .expect("start a runtime")
            .block_on(async {
                let pool = super::super::tests::migrated_pool().await;
                let opus = "Claude Opus 5.5";
                ensure(&pool, "claude", &[catalog_model("claude-opus-5-5", opus)]).await;
                ensure(&pool, "github", &[catalog_model("claude-opus-5.5", opus)]).await;
                let models = [
                    catalog_model("anthropic/claude-opus-5.5", opus),
                    catalog_model("opencode/claude-opus-5.5", opus),
                    catalog_model("openrouter/anthropic/claude-opus-5.5", opus),
                ];
                for _ in 0..2 {
                    ensure(&pool, "opencode", &models).await;
                }
                assert_eq!(
                    agent_names(&pool, "claude").await,
                    ["Opus", "Opus 5.5 (off)"]
                );
                assert_eq!(
                    agent_names(&pool, "github").await,
                    ["Opus 5.5 Copilot (off)"]
                );
                assert_eq!(
                    agent_names(&pool, "opencode").await,
                    [
                        "Opus 5.5 OpenCode (off)",
                        "Opus 5.5 anthropic OpenCode (off)",
                        "Opus 5.5 openrouter OpenCode (off)",
                    ]
                );
                let own = catalog_agent_id("opencode", "opencode/claude-opus-5.5").unwrap();
                assert_eq!(name_of(&pool, &own).await, "Opus 5.5 OpenCode");
            });
    }

    #[test]
    fn stored_model_agents_take_the_current_name_and_named_agents_keep_theirs() {
        tokio::runtime::Runtime::new()
            .expect("start a runtime")
            .block_on(async {
                let pool = super::super::tests::migrated_pool().await;
                let stored = |model: &str, name: &str| CatalogAgent {
                    model_id: ModelId::new(model).unwrap(),
                    display_name: name.to_string(),
                    model_options: Vec::new(),
                    archived: true,
                };
                let nano = stored("gpt-5.4-nano", "nano 5.4");
                ensure_provider_agents(&pool, &family("codex", vec![nano]))
                    .await
                    .unwrap();
                let kimi = stored("kimi-k3", "Kimi K3");
                ensure_provider_agents(&pool, &family("github", vec![kimi]))
                    .await
                    .unwrap();
                let github = ProviderFamilyId::new("github").unwrap();
                create_custom_agent(&pool, &github, "Claude-opus", &policy("claude-opus-5.5"))
                    .await
                    .unwrap();

                ensure(&pool, "codex", &[]).await;
                ensure(&pool, "github", &[]).await;
                assert_eq!(
                    name_of(&pool, &catalog_agent_id("codex", "gpt-5.4-nano").unwrap()).await,
                    "GPT 5.4 nano"
                );
                assert_eq!(
                    agent_names(&pool, "github").await,
                    ["Claude-opus", "Kimi K3 Copilot (off)"]
                );
            });
    }

    #[test]
    fn a_line_named_like_a_persons_agent_adds_its_provider() {
        tokio::runtime::Runtime::new()
            .expect("start a runtime")
            .block_on(async {
                let pool = super::super::tests::migrated_pool().await;
                let claude = ProviderFamilyId::new("claude").unwrap();
                create_custom_agent(&pool, &claude, "krypton", &policy("sonnet"))
                    .await
                    .unwrap();
                ensure(
                    &pool,
                    "google",
                    &[catalog_model("gemini-krypton", "Gemini Krypton")],
                )
                .await;
                assert_eq!(agent_names(&pool, "google").await, ["Krypton Google"]);
            });
    }

    /// Ensures the agents of `family` for a device whose catalog holds `models`.
    async fn ensure(pool: &SqlitePool, family: &str, models: &[ProviderModel]) {
        let catalog = family_catalog_of(family, models);
        ensure_provider_agents(pool, &BTreeMap::from([(family.to_string(), catalog)]))
            .await
            .unwrap();
    }

    /// The names of the agents of `family` in order, with the ones turned off marked.
    async fn agent_names(pool: &SqlitePool, family: &str) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT participant.display_name
                    || CASE WHEN participant.archived_at IS NULL THEN '' ELSE ' (off)' END
             FROM chat_agents agent
             JOIN chat_participants participant ON participant.id = agent.participant_id
             WHERE agent.provider_family_id = ?
             ORDER BY participant.display_name",
        )
        .bind(family)
        .fetch_all(pool)
        .await
        .unwrap()
    }

    async fn name_of(pool: &SqlitePool, agent_id: &str) -> String {
        sqlx::query_scalar("SELECT display_name FROM chat_participants WHERE id = ?")
            .bind(agent_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    fn catalog_model(id: &str, display_name: &str) -> ProviderModel {
        ProviderModel {
            id: ModelId::new(id).unwrap(),
            display_name: display_name.to_string(),
            description: None,
            context_limit: None,
            availability: ModelAvailability::Available,
            capabilities: Vec::new(),
            options: Vec::new(),
        }
    }

    fn effort(values: &[&str]) -> ModelOptionDefinition {
        ModelOptionDefinition::Choice {
            key: "effort".to_string(),
            label: "Effort".to_string(),
            description: None,
            options: values
                .iter()
                .map(|value| ModelChoiceOption {
                    value: value.to_string(),
                    label: value.to_string(),
                    description: None,
                })
                .collect(),
            default_value: None,
        }
    }

    fn chosen(value: &str) -> Option<ModelOptionSelection> {
        Some(ModelOptionSelection {
            key: "effort".to_string(),
            value: ModelOptionValue::Choice(value.to_string()),
        })
    }

    #[test]
    fn a_new_model_agent_starts_at_medium_else_the_highest_effort() {
        assert_eq!(
            default_effort(&[effort(&["low", "medium", "high"])]),
            chosen("medium")
        );
        assert_eq!(default_effort(&[effort(&["low", "high"])]), chosen("high"));
        assert_eq!(default_effort(&[effort(&[])]), None);
        assert_eq!(default_effort(&[]), None);
        let speed = ModelOptionDefinition::Choice {
            key: "speed".to_string(),
            label: "Speed".to_string(),
            description: None,
            options: Vec::new(),
            default_value: None,
        };
        assert_eq!(default_effort(&[speed]), None);
    }

    #[test]
    fn every_runnable_catalog_model_gets_an_agent_that_starts_off() {
        let mut gone = catalog_model("claude-opus-4-1", "Opus 4.1");
        gone.availability = ModelAvailability::Unavailable;
        let mut sonnet = catalog_model("claude-sonnet-5", "Sonnet 5");
        sonnet.options = vec![effort(&["low", "medium", "high"])];
        let models = [
            catalog_model("opus", "Opus 5.5"),
            catalog_model("claude-opus-4-8", "Opus 4.8"),
            sonnet,
            gone,
        ];

        let all = catalog_agents_of("claude", &models);
        assert_eq!(
            all.iter()
                .map(|agent| (agent.display_name.as_str(), agent.archived))
                .collect::<Vec<_>>(),
            [("Opus 4.8", true), ("Sonnet 5", true)]
        );
        assert_eq!(
            all[1].model_options,
            chosen("medium").into_iter().collect::<Vec<_>>()
        );
    }

    #[test]
    fn ensuring_a_family_again_converges_on_one_agent_with_its_derived_id() {
        tokio::runtime::Runtime::new()
            .expect("start a runtime")
            .block_on(async {
                let pool = super::super::tests::migrated_pool().await;
                let luna = CatalogAgent {
                    model_id: ModelId::new("gpt-6-luna").unwrap(),
                    display_name: "Luna 6".to_string(),
                    model_options: chosen("medium").into_iter().collect(),
                    archived: false,
                };
                let hidden = CatalogAgent {
                    model_id: ModelId::new("gpt-5.6-terra").unwrap(),
                    display_name: "Terra 5.6".to_string(),
                    model_options: Vec::new(),
                    archived: true,
                };
                let clash = CatalogAgent {
                    model_id: ModelId::new("sol-preview").unwrap(),
                    display_name: "sol".to_string(),
                    model_options: Vec::new(),
                    archived: false,
                };
                let agents = vec![luna.clone(), hidden.clone(), clash];

                ensure_provider_agents(&pool, &family("codex", agents.clone()))
                    .await
                    .unwrap();
                let mut renamed = agents.clone();
                renamed[0].display_name = "Luna 6 elsewhere".to_string();
                renamed[1].archived = false;
                ensure_provider_agents(&pool, &family("codex", renamed))
                    .await
                    .unwrap();

                let mut rows: Vec<(String, String, bool)> = sqlx::query_as(
                    "SELECT agent.participant_id, participant.display_name,
                        participant.archived_at IS NOT NULL
                 FROM chat_agents agent
                 JOIN chat_participants participant ON participant.id = agent.participant_id
                 WHERE agent.provider_family_id = 'codex'",
                )
                .fetch_all(&pool)
                .await
                .unwrap();
                rows.sort();
                let mut expected = Vec::new();
                for (line, name) in [
                    ("astra", "Astra"),
                    ("sol", "Sol"),
                    ("terra", "Terra"),
                    ("luna", "Luna"),
                ] {
                    expected.push((
                        line_agent_id("codex", line).unwrap(),
                        name.to_string(),
                        false,
                    ));
                }
                for (agent, archived) in [(&luna, false), (&hidden, true)] {
                    expected.push((
                        catalog_agent_id("codex", agent.model_id.as_str()).unwrap(),
                        agent.display_name.clone(),
                        archived,
                    ));
                }
                expected.sort();
                assert_eq!(rows, expected);

                let luna_id =
                    ChatParticipantId::new(catalog_agent_id("codex", "gpt-6-luna").unwrap())
                        .unwrap();
                let read = super::super::reads::read_agent(
                    &pool,
                    &luna_id,
                    &LocalProviderInstances::new(),
                )
                .await
                .unwrap();
                assert_eq!(read.agent_kind, ChatAgentKind::Model);
                let policy = read.latest_policy.unwrap();
                assert_eq!(policy.model_id, Some(luna.model_id));
                assert_eq!(policy.model_options, luna.model_options);
            });
    }
}
