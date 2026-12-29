//! Website categories: the built-in definitions, custom category sites, and the one rule that
//! decides whether a site belongs to a category.
//!
//! The browser host blocks by these definitions and the app counts category usage limits with
//! them, so a site that uses up a budget is also a site the exhausted budget closes.

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// The embedded built-in category definitions, shared with the frontend.
pub const WEBSITE_CATEGORIES_JSON: &str =
    include_str!("../../../apps/client/src/lib/distractions/categories.json");

/// A built-in category and the sites it covers.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebsiteCategory {
    pub id: String,
    pub label: String,
    /// Hosts, with their subdomains, that the category covers.
    #[serde(default)]
    hosts: HashSet<String>,
    /// Hosts, with their subdomains, that the category never covers.
    #[serde(default)]
    allowed_hosts: HashSet<String>,
    #[serde(default)]
    domain_keywords: Vec<String>,
    /// Harmless words that contain a domain keyword; they are ignored in the keyword search.
    #[serde(default)]
    allowed_domain_words: Vec<String>,
    /// Complete subreddit names, for words too common to search inside other names.
    #[serde(default)]
    reddit_subreddits: Vec<String>,
    #[serde(default)]
    reddit_subreddit_keywords: Vec<String>,
    /// Whether the category blocks before the vault records a choice.
    #[serde(default = "enabled_by_default")]
    pub default_enabled: bool,
}

fn enabled_by_default() -> bool {
    true
}

impl WebsiteCategory {
    /// Whether the category covers `host`. The path of `url` tells apart the subreddits of Reddit.
    pub fn matches(&self, host: &str, url: Option<&str>) -> bool {
        if covers_host(&self.allowed_hosts, host) {
            return false;
        }
        if covers_host(&self.hosts, host) {
            return true;
        }
        // The space keeps the text around a removed word from joining into a new keyword.
        let searched_host = self
            .allowed_domain_words
            .iter()
            .fold(host.to_string(), |text, word| text.replace(word, " "));
        if self
            .domain_keywords
            .iter()
            .any(|keyword| searched_host.contains(keyword))
        {
            return true;
        }
        if !host_matches_rule(host, "reddit.com") {
            return false;
        }
        let Some(subreddit) = url.and_then(subreddit_from_url) else {
            return false;
        };
        self.reddit_subreddits.contains(&subreddit)
            || self
                .reddit_subreddit_keywords
                .iter()
                .any(|keyword| subreddit.contains(keyword))
    }
}

/// The built-in categories in display order.
pub fn website_categories() -> &'static [WebsiteCategory] {
    static CATEGORIES: OnceLock<Vec<WebsiteCategory>> = OnceLock::new();
    CATEGORIES.get_or_init(|| parse_website_categories(WEBSITE_CATEGORIES_JSON))
}

/// The built-in category `id` names.
pub fn website_category(id: &str) -> Option<&'static WebsiteCategory> {
    website_categories()
        .iter()
        .find(|category| category.id == id)
}

fn parse_website_categories(json: &str) -> Vec<WebsiteCategory> {
    let categories: Vec<WebsiteCategory> =
        serde_json::from_str(json).expect("embedded distraction categories must be valid JSON");
    let mut seen_ids = HashSet::new();
    for category in &categories {
        assert!(
            !category.id.trim().is_empty(),
            "embedded distraction category id must not be empty"
        );
        assert!(
            !category.label.trim().is_empty(),
            "embedded distraction category label must not be empty"
        );
        assert!(
            seen_ids.insert(category.id.as_str()),
            "embedded distraction category ids must be unique"
        );
    }
    categories
}

/// The sites every built-in and custom category of one vault covers, for usage limits. A limit
/// counts a category whether or not the category is blocked, and leaves excepted sites out.
#[derive(Clone, Debug, Default)]
pub struct CategoryWebsites {
    custom: HashMap<String, HashSet<String>>,
    exceptions: HashSet<String>,
}

impl CategoryWebsites {
    /// Reads the custom categories and site exceptions of a `distractions` value.
    pub fn from_rules(distractions: &Value) -> Self {
        let custom = distractions
            .get("customCategoryStacks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|category| {
                let id = category.get("id")?.as_str()?;
                Some((id.to_owned(), enabled_hosts(category.get("hosts"))))
            })
            .collect();
        Self {
            custom,
            exceptions: enabled_hosts(distractions.get("exceptionHosts")),
        }
    }

    /// Whether the category `id` covers `host`. Accounting records hosts without paths, so a
    /// subreddit is never told apart here.
    pub fn contains(&self, id: &str, host: &str) -> bool {
        if covers_host(&self.exceptions, host) {
            return false;
        }
        match self.custom.get(id) {
            Some(hosts) => covers_host(hosts, host),
            None => website_category(id).is_some_and(|category| category.matches(host, None)),
        }
    }
}

fn enabled_hosts(rules: Option<&Value>) -> HashSet<String> {
    rules
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|rule| rule.get("enabled").and_then(Value::as_bool) == Some(true))
        .filter_map(|rule| normalize_host_rule(rule.get("host")?.as_str()?))
        .collect()
}

/// Digests what decides which usage a limit counts, so derived budget exhaustion stays bound to
/// that exact configuration. Categories and exceptions take part only when a limit counts a
/// category, so other limits keep their published totals when an unrelated rule changes.
pub fn limit_configuration_digest(root: &Value) -> Result<String, serde_json::Error> {
    let limits = root.pointer("/distractions/limits").unwrap_or(&Value::Null);
    let counts_categories = limits
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|limit| limit.get("categories").and_then(Value::as_array))
        .any(|categories| !categories.is_empty());
    let bytes = if counts_categories {
        let rules = &root["distractions"];
        serde_json::to_vec(&json!([
            limits,
            rules["customCategoryStacks"],
            rules["exceptionHosts"],
            rules["exceptionApps"],
        ]))?
    } else {
        serde_json::to_vec(limits)?
    };
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

/// Normalizes a host or `*.` host pattern, or `None` when `input` is not one.
pub fn normalize_host_rule(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('.').to_ascii_lowercase();
    let host = trimmed.strip_prefix("*.").unwrap_or(&trimmed);
    if host.is_empty() || host.contains('*') || host.contains(' ') || host.contains('@') {
        return None;
    }
    Some(host.to_string())
}

/// Whether `host` is `rule_host` or one of its subdomains.
pub fn host_matches_rule(host: &str, rule_host: &str) -> bool {
    host == rule_host
        || host
            .strip_suffix(rule_host)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

/// Whether `hosts` lists `host` or a domain above it.
fn covers_host(hosts: &HashSet<String>, host: &str) -> bool {
    std::iter::successors(Some(host), |name| {
        name.split_once('.').map(|(_, parent)| parent)
    })
    .any(|name| hosts.contains(name))
}

fn subreddit_from_url(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let path_start = rest.find('/')?;
    let path = rest[path_start..]
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let subreddit = path.strip_prefix("/r/")?.split('/').next()?;
    (!subreddit.is_empty()).then(|| subreddit.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_websites_cover_subdomains_custom_sites_and_exceptions() {
        let websites = CategoryWebsites::from_rules(&json!({
            "customCategoryStacks": [{
                "id": "mine",
                "enabled": false,
                "hosts": [
                    { "host": "forum.example", "enabled": true },
                    { "host": "off.example", "enabled": false },
                ],
            }],
            "exceptionHosts": [{ "host": "business.instagram.com", "enabled": true }],
        }));

        assert!(websites.contains("social-media", "www.instagram.com"));
        assert!(!websites.contains("social-media", "business.instagram.com"));
        assert!(!websites.contains("social-media", "notinstagram.com"));
        assert!(websites.contains("mine", "a.forum.example"));
        assert!(!websites.contains("mine", "off.example"));
        assert!(!websites.contains("unknown", "forum.example"));
    }

    #[test]
    fn limit_digest_follows_categories_only_when_a_limit_counts_one() {
        let root = |categories: Value, exceptions: Value| {
            json!({ "distractions": {
                "limits": { "enabled": true, "items": [{ "id": "a", "categories": categories }] },
                "exceptionHosts": exceptions,
            }})
        };
        let exception = json!([{ "host": "a.example", "enabled": true }]);
        let digest = |root: &Value| limit_configuration_digest(root).unwrap();

        assert_eq!(
            digest(&root(json!([]), json!([]))),
            digest(&root(json!([]), exception.clone()))
        );
        assert_ne!(
            digest(&root(json!(["gaming"]), json!([]))),
            digest(&root(json!(["gaming"]), exception))
        );
    }
}
