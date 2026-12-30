//! Which recorded sources the current rules name, and what groups them.

use std::collections::{HashMap, HashSet};

use ganbaru_distractions_authority::website_categories::normalize_host_rule;
use serde::Deserialize;
use serde_json::Value;

use super::{SourceType, StatisticsScope};
use crate::app_categories::CategoryMembers;
use crate::config::{
    DesktopAppRule, DistractionsConfig, DistractionsMode, HostRule, built_in_categories,
};
use crate::contracts::DistractionsDesktopAppCandidate;
use crate::limits::{
    LimitsConfig, MAX_MATCH_COMPARISONS, MAX_SOURCE_KEY_BYTES, UsageLimit, UsageSourceDay, matches,
    normalize_usage_host, parse_config,
};
use crate::rules::{app_name_key, normalize_process_match_names};

/// The hosts and apps that the block lists name. A rule that is turned off still names its
/// source, as a disabled limit still counts its usage.
#[derive(Clone, Debug, Default)]
struct BlockLists {
    hosts: HashSet<String>,
    /// Hosts that are never blocked, also below a blocked host.
    exception_hosts: HashSet<String>,
    packages: HashSet<String>,
    processes: HashSet<String>,
}

impl BlockLists {
    fn from_config(config: &DistractionsConfig) -> Self {
        Self {
            // The other mode blocks every host outside its list, so it names no host to block.
            hosts: match config.mode {
                DistractionsMode::Blacklist => rule_hosts(&config.blocked_hosts).collect(),
                DistractionsMode::Whitelist => HashSet::new(),
            },
            exception_hosts: active_exception_hosts(config),
            packages: config
                .mobile
                .blocked_apps
                .iter()
                .map(|app| app_name_key(&app.package_name))
                .collect(),
            processes: config
                .desktop
                .blocked_apps
                .iter()
                .flat_map(process_keys)
                .collect(),
        }
    }

    /// The one rule of the block list of `source_type` that `target` addresses, or empty lists
    /// when that list has no such rule. The stored blocked websites count in every mode.
    fn from_target(config: &DistractionsConfig, source_type: SourceType, target: &str) -> Self {
        let mut lists = Self::default();
        match source_type {
            SourceType::Website => {
                let target = normalize_host_rule(target);
                lists.hosts = rule_hosts(&config.blocked_hosts)
                    .filter(|host| Some(host) == target.as_ref())
                    .collect();
                lists.exception_hosts = active_exception_hosts(config);
            }
            SourceType::MobileApp => {
                let target = app_name_key(target);
                lists.packages = config
                    .mobile
                    .blocked_apps
                    .iter()
                    .map(|app| app_name_key(&app.package_name))
                    .filter(|package| *package == target)
                    .collect();
            }
            SourceType::DesktopApp => {
                lists.processes = config
                    .desktop
                    .blocked_apps
                    .iter()
                    .filter(|app| app.identity == target)
                    .flat_map(process_keys)
                    .collect();
            }
        }
        lists
    }

    fn name(&self, source_type: SourceType, key: &str) -> bool {
        match source_type {
            SourceType::Website => {
                covers_host(&self.hosts, key) && !covers_host(&self.exception_hosts, key)
            }
            SourceType::DesktopApp => self.processes.contains(key),
            SourceType::MobileApp => self.packages.contains(key),
        }
    }
}

fn rule_hosts(rules: &[HostRule]) -> impl Iterator<Item = String> {
    rules
        .iter()
        .filter_map(|rule| normalize_host_rule(&rule.host))
}

fn active_exception_hosts(config: &DistractionsConfig) -> HashSet<String> {
    config
        .exception_hosts
        .iter()
        .filter(|rule| rule.enabled)
        .filter_map(|rule| normalize_host_rule(&rule.host))
        .collect()
}

/// The keys of the processes that a desktop rule matches.
fn process_keys(app: &DesktopAppRule) -> impl Iterator<Item = String> {
    normalize_process_match_names(&app.name, app.match_names.clone())
        .into_iter()
        .map(|name| app_name_key(&name))
}

/// Whether `hosts` lists `host` or a domain above it.
fn covers_host(hosts: &HashSet<String>, host: &str) -> bool {
    std::iter::successors(Some(host), |name| {
        name.split_once('.').map(|(_, parent)| parent)
    })
    .any(|name| hosts.contains(name))
}

/// The current rules of a vault, as statistics group recorded sources by them.
#[derive(Clone, Debug)]
pub struct SourceRules {
    members: CategoryMembers,
    limits: LimitsConfig,
    /// Built-in categories in display order, then custom categories in stored order.
    category_ids: Vec<String>,
    blocked: BlockLists,
    config: DistractionsConfig,
    /// Name comparisons that checking one source against every limit can take.
    limit_comparisons: usize,
}

impl SourceRules {
    /// Reads a rules snapshot, which also holds the apps of the phones in sync.
    pub fn from_root(root: &Value) -> Result<Self, String> {
        let config = DistractionsConfig::deserialize(&root["distractions"])
            .map_err(|error| format!("invalid distraction rules: {error}"))?;
        let limits = parse_config(root)?;
        let limit_comparisons = limits
            .items
            .iter()
            .flat_map(|limit| &limit.entries)
            .map(|entry| entry.desktop_app_match_names.len().max(1))
            .sum();
        Ok(Self {
            members: CategoryMembers::from_root(root)?,
            limits,
            category_ids: built_in_categories()
                .iter()
                .map(|category| category.id.clone())
                .chain(
                    config
                        .custom_category_stacks
                        .iter()
                        .map(|category| category.id.clone()),
                )
                .collect(),
            blocked: BlockLists::from_config(&config),
            config,
            limit_comparisons,
        })
    }

    /// Lets categories cover the desktop apps installed on this computer, beyond the well-known
    /// ones.
    pub fn add_installed_apps(&mut self, apps: &[DistractionsDesktopAppCandidate]) {
        self.members.add_installed_apps(apps);
    }

    /// The configured limits in stored order.
    pub(super) fn limits(&self) -> &[UsageLimit] {
        &self.limits.items
    }

    /// A classifier for one read. With a `target` it includes only the sources that this rule of
    /// the block list of the scope matches, which is none when the list has no such rule.
    pub(super) fn classifier(
        &self,
        scope: StatisticsScope,
        target: Option<&str>,
    ) -> Result<Classifier<'_>, String> {
        let target = target
            .map(|target| {
                if target.len() > MAX_SOURCE_KEY_BYTES {
                    return Err("statistics target is too long");
                }
                let source_type = scope
                    .source_type()
                    .ok_or("the limits scope takes no statistics target")?;
                Ok(BlockLists::from_target(&self.config, source_type, target))
            })
            .transpose()?;
        Ok(Classifier {
            rules: self,
            category_ids: self.category_ids.iter().map(String::as_str).collect(),
            scope,
            target,
            known: HashMap::new(),
            sources: Vec::new(),
            comparisons: 0,
            truncated: false,
        })
    }
}

/// A source that the scope includes.
#[derive(Clone, Debug)]
pub(super) struct IncludedSource<'a> {
    pub source_type: SourceType,
    pub key: String,
    pub category: Option<&'a str>,
    /// Positions of the limits that count the source, for the limits scope only.
    pub limits: Vec<usize>,
}

/// Classifies each distinct source of one read once.
pub(super) struct Classifier<'a> {
    rules: &'a SourceRules,
    category_ids: Vec<&'a str>,
    scope: StatisticsScope,
    /// The only rule whose sources count, when the read is about one rule.
    target: Option<BlockLists>,
    /// The position in `sources` of each recorded key, or `None` when the scope leaves it out.
    known: HashMap<SourceType, HashMap<String, Option<usize>>>,
    sources: Vec<IncludedSource<'a>>,
    comparisons: usize,
    truncated: bool,
}

impl<'a> Classifier<'a> {
    /// The position of a recorded source in [`Self::sources`], or `None` when the scope leaves it
    /// out. Spellings of one source share a position.
    pub fn include(&mut self, source_type: SourceType, recorded_key: &str) -> Option<usize> {
        if let Some(position) = self.known_position(source_type, recorded_key) {
            return position;
        }
        let key = canonical_key(source_type, recorded_key);
        let position = self
            .known_position(source_type, &key)
            .unwrap_or_else(|| self.classify(source_type, &key));
        let known = self.known.entry(source_type).or_default();
        known.insert(recorded_key.to_owned(), position);
        known.insert(key, position);
        position
    }

    /// How many limits are configured.
    pub fn limit_count(&self) -> usize {
        self.rules.limits().len()
    }

    /// The included sources in the order they were first seen.
    pub fn sources(&self) -> &[IncludedSource<'a>] {
        &self.sources
    }

    /// Whether the matching bound left sources out.
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    fn known_position(&self, source_type: SourceType, key: &str) -> Option<Option<usize>> {
        self.known.get(&source_type)?.get(key).copied()
    }

    fn classify(&mut self, source_type: SourceType, key: &str) -> Option<usize> {
        let targeted = match &self.target {
            Some(target) if !target.name(source_type, key) => return None,
            target => target.is_some(),
        };
        let comparisons = self.comparisons + self.category_ids.len() + self.rules.limit_comparisons;
        if comparisons > MAX_MATCH_COMPARISONS {
            self.truncated = true;
            return None;
        }
        self.comparisons = comparisons;
        let covering = self
            .rules
            .members
            .covering(&self.category_ids, source_type.as_usage(), key);
        let mut limits = Vec::new();
        let included = match self.scope {
            StatisticsScope::Limits => {
                limits = self.counting_limits(source_type, key, &covering);
                !limits.is_empty()
            }
            StatisticsScope::Websites
            | StatisticsScope::MobileApps
            | StatisticsScope::DesktopApps => {
                targeted
                    || !covering.is_empty()
                    || self.rules.blocked.name(source_type, key)
                    || !self.counting_limits(source_type, key, &covering).is_empty()
            }
        };
        included.then(|| {
            self.sources.push(IncludedSource {
                source_type,
                key: key.to_owned(),
                category: covering
                    .first()
                    .map(|&position| self.category_ids[position]),
                limits,
            });
            self.sources.len() - 1
        })
    }

    /// The limits that count a source through an entry or a category, each once.
    fn counting_limits(
        &self,
        source_type: SourceType,
        key: &str,
        covering: &[usize],
    ) -> Vec<usize> {
        let source = UsageSourceDay {
            source_type: source_type.as_usage().to_owned(),
            source_key: key.to_owned(),
            local_date: String::new(),
            elapsed_seconds: 0,
        };
        self.rules
            .limits()
            .iter()
            .enumerate()
            .filter(|(_, limit)| {
                limit.entries.iter().any(|entry| matches(entry, &source))
                    || limit.categories.iter().any(|id| {
                        covering
                            .iter()
                            .any(|&position| self.category_ids[position] == id)
                    })
            })
            .map(|(position, _)| position)
            .collect()
    }
}

/// The one spelling of a source. Block events keep the case of a package that usage lowers.
pub(super) fn canonical_key(source_type: SourceType, recorded_key: &str) -> String {
    match source_type {
        SourceType::Website => normalize_usage_host(recorded_key),
        SourceType::DesktopApp | SourceType::MobileApp => None,
    }
    .unwrap_or_else(|| app_name_key(recorded_key))
}
