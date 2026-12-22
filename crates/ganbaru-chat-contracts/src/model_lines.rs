//! How model names are read: which company makes a model, which of the company's lines it belongs
//! to, such as Opus, Luna, or Neon, which version it is, and the short name people tag it by.
//!
//! Companies name their models by different rules and change them without notice, so everything a
//! company decides lives in one table shared with the frontend, `model-lines.json`. A name the
//! table does not know keeps the company's full wording and gets no line, so a new naming scheme
//! reads plainly until the table learns it. The frontend twin is
//! `apps/client/src/lib/chat/models/model-lines.ts`; both run the cases of
//! `apps/client/test-fixtures/chat-model-names.json`.

use crate::models::{ModelAvailability, ModelId, ProviderModel};
use crate::provider_names::provider_agent_suffix;
use serde::Deserialize;
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::sync::LazyLock;

const TABLE_JSON: &str = include_str!("../../../apps/client/src/lib/chat/models/model-lines.json");

/// The most parts a version is read with, such as 5.5.1.
const MAX_VERSION_PARTS: usize = 3;
/// The most digits of a version's first part; longer numbers are dates and build numbers.
const MAX_MAJOR_DIGITS: usize = 3;
/// The most digits of a version's later parts; longer numbers are dates and build numbers.
const MAX_MINOR_DIGITS: usize = 2;
/// Variant words that trade the balanced setting for speed, price, or maximum effort.
const VARIANT_WORDS: &[&str] = &[
    "fast", "max", "xhigh", "low", "thinking", "mini", "nano", "lite", "flash", "spark",
];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ModelLineTable {
    companies: Vec<ModelCompany>,
    /// Words that size or time a model without naming it, so `GPT 5.4 mini` keeps its `GPT`.
    size_words: Vec<String>,
}

/// One company of the table.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ModelCompany {
    pub(crate) id: String,
    /// The provider family that runs the company's models natively.
    #[serde(default)]
    family: Option<String>,
    /// Words that name the company or its models without naming a line.
    brands: Vec<String>,
    /// The company's lines, strongest first.
    #[serde(default)]
    lines: Vec<String>,
    /// Names the company's own scheme gives lines it has not released.
    #[serde(default)]
    future_lines: Vec<String>,
    /// The lines in the order a new agent prefers them: the balanced one first.
    #[serde(default)]
    pub(crate) recommended: Vec<String>,
    /// The lines whose agent exists before a catalog confirms them.
    #[serde(default)]
    every_account: Vec<String>,
    /// The lines whose agent starts turned off, since another line replaces them.
    #[serde(default)]
    starts_off: Vec<String>,
    /// Whether the company's catalog order is its own ranking, which only the frontend reads.
    #[serde(default, rename = "ownCatalogOrder")]
    _own_catalog_order: bool,
    /// Whether 4.20 comes before 4.7, as decimals do.
    #[serde(default)]
    decimal_versions: bool,
    /// Whether only a model with a version belongs to a line, because the line is the brand.
    #[serde(default)]
    versioned_only: bool,
    /// Words of models that carry a line's word without belonging to it.
    #[serde(default)]
    not_of_line: Vec<String>,
}

static TABLE: LazyLock<ModelLineTable> = LazyLock::new(|| {
    serde_json::from_str(TABLE_JSON).expect("the embedded model line table is valid")
});

impl ModelCompany {
    fn all_lines(&self) -> impl Iterator<Item = &str> {
        self.lines
            .iter()
            .chain(&self.future_lines)
            .map(String::as_str)
    }

    /// Whether the company names model lines, which makes its versions and tiers comparable.
    pub(crate) fn has_lines(&self) -> bool {
        !self.lines.is_empty()
    }

    fn is_brand(&self, word: &str) -> bool {
        self.brands.iter().any(|brand| {
            word.strip_prefix(brand.as_str()).is_some_and(|rest| {
                rest.is_empty() || rest.starts_with(|next: char| next.is_ascii_digit())
            })
        })
    }

    /// Whether a model whose id and name hold `words` belongs to `line`.
    fn runs_line(&self, line: &str, words: &[String], has_version: bool) -> bool {
        words.iter().any(|word| word == line)
            && (has_version || !self.versioned_only)
            && !words.iter().any(|word| self.not_of_line.contains(word))
    }
}

fn family_company(family_id: &str) -> Option<&'static ModelCompany> {
    TABLE
        .companies
        .iter()
        .find(|company| company.family.as_deref() == Some(family_id))
}

/// The table's company with the id `id`.
pub(crate) fn company_by_id(id: &str) -> Option<&'static ModelCompany> {
    TABLE.companies.iter().find(|company| company.id == id)
}

/// The place of `company` in the table, which orders companies.
pub(crate) fn company_index(company: &ModelCompany) -> usize {
    TABLE
        .companies
        .iter()
        .position(|entry| entry.id == company.id)
        .unwrap_or(TABLE.companies.len())
}

/// The company that makes the model `model_id` named `display_name`: the one a brand word names,
/// first in the model's own id and name and then in the upstream provider its id starts with, else
/// `native`, else the one a line word names.
pub(crate) fn model_company(
    native: Option<&'static ModelCompany>,
    model_id: &str,
    display_name: &str,
) -> Option<&'static ModelCompany> {
    let own = words(&format!("{} {display_name}", own_id(model_id)));
    let branded = |words: &[String]| {
        TABLE
            .companies
            .iter()
            .find(|company| words.iter().any(|word| company.is_brand(word)))
    };
    branded(&own)
        .or_else(|| branded(&words(model_id)))
        .or(native)
        .or_else(|| {
            // Chemical elements are everyday words, so they name a line only next to their brand.
            TABLE
                .companies
                .iter()
                .filter(|company| company.future_lines.is_empty())
                .find(|company| own.iter().any(|word| company.lines.contains(word)))
        })
}

/// Every model line the provider family `family_id` can offer as a built-in agent, strongest
/// first, with the names its company has yet to use last. A family that serves several companies
/// has none.
pub fn family_model_lines(family_id: &str) -> impl Iterator<Item = &'static str> {
    family_company(family_id)
        .into_iter()
        .flat_map(ModelCompany::all_lines)
}

/// The provider families whose company names model lines.
pub fn families_with_lines() -> impl Iterator<Item = &'static str> {
    TABLE
        .companies
        .iter()
        .filter_map(|company| company.family.as_deref())
}

/// Whether the provider family `family_id` offers the line `line`, ignoring case.
pub fn is_family_line(family_id: &str, line: &str) -> bool {
    family_model_lines(family_id).any(|entry| entry.eq_ignore_ascii_case(line))
}

/// Whether `name` is a released model line of any company, ignoring case, so no person's agent
/// can take it.
pub fn is_model_line(name: &str) -> bool {
    TABLE
        .companies
        .iter()
        .flat_map(|company| &company.lines)
        .any(|line| line.eq_ignore_ascii_case(name))
}

/// The lines of `family_id` that get a built-in agent for a device whose catalog holds `models`:
/// each line the catalog offers a model of, or, before a catalog loads, those every account can
/// run.
pub fn offered_lines(family_id: &str, models: &[ProviderModel]) -> Vec<&'static str> {
    let Some(company) = family_company(family_id) else {
        return Vec::new();
    };
    let named: BTreeSet<String> = models.iter().flat_map(model_words).collect();
    company
        .all_lines()
        .filter(|line| {
            if models.is_empty() {
                company.every_account.iter().any(|entry| entry == line)
            } else {
                named.contains(*line) && newest_model_of_line(family_id, line, models).is_some()
            }
        })
        .collect()
}

/// Whether the built-in agent of `line` starts turned off.
pub fn line_starts_off(family_id: &str, line: &str) -> bool {
    family_company(family_id)
        .is_some_and(|company| company.starts_off.iter().any(|entry| entry == line))
}

/// The id of the newest model of `line` that `models`, the catalog of `family_id`, offers, such as
/// `gpt-5.6-sol` for `sol`, or `None` when nothing selectable of that line is left. Plain variants
/// win over fast, low-effort, or maximum-effort ones.
pub fn newest_model_of_line(
    family_id: &str,
    line: &str,
    models: &[ProviderModel],
) -> Option<ModelId> {
    let company = family_company(family_id)?;
    let line = company
        .all_lines()
        .find(|entry| entry.eq_ignore_ascii_case(line))?;
    models
        .iter()
        .filter(|model| {
            matches!(
                model.availability,
                ModelAvailability::Available
                    | ModelAvailability::Stale
                    | ModelAvailability::Unknown
            ) && is_line_model(company, line, model)
        })
        .enumerate()
        .min_by_key(|(index, model)| {
            let (variants, extra) = variant_counts(model);
            (
                Reverse(company_version(company, model)),
                variants,
                extra,
                *index,
            )
        })
        .map(|(_, model)| model.id.clone())
}

fn is_line_model(company: &'static ModelCompany, line: &str, model: &ProviderModel) -> bool {
    let id = model.id.as_str();
    model_company(Some(company), id, &model.display_name)
        .is_some_and(|maker| maker.id == company.id)
        && company.runs_line(
            line,
            &model_words(model),
            !model_version(id, &model.display_name, false).is_empty(),
        )
}

/// The place in `company`'s recommended lines of the line `model` belongs to, after all of them
/// for a model of no recommended line.
pub(crate) fn recommended_line_rank(
    company: &'static ModelCompany,
    model: &ProviderModel,
) -> usize {
    company
        .recommended
        .iter()
        .position(|line| is_line_model(company, line, model))
        .unwrap_or(company.recommended.len())
}

/// How many words of `model` trade its balanced setting for another, and how many name neither its
/// company, its line, nor its version.
pub(crate) fn variant_counts(model: &ProviderModel) -> (usize, usize) {
    let words = model_words(model);
    let variants = words
        .iter()
        .filter(|word| VARIANT_WORDS.contains(&word.as_str()))
        .count();
    let extra = words.iter().filter(|word| !is_identity_word(word)).count();
    (variants, extra)
}

fn is_identity_word(word: &str) -> bool {
    word.chars().all(|character| character.is_ascii_digit())
        || TABLE.companies.iter().any(|company| {
            company.brands.iter().any(|brand| brand == word)
                || company.lines.iter().any(|line| line == word)
        })
}

/// The version of `model` as `company` compares versions.
pub(crate) fn company_version(company: &ModelCompany, model: &ProviderModel) -> Vec<u64> {
    model_version(
        model.id.as_str(),
        &model.display_name,
        company.decimal_versions,
    )
}

/// The version a model's name gives, else the one its id gives.
fn model_version(model_id: &str, display_name: &str, decimal: bool) -> Vec<u64> {
    let version = version_in(display_name, decimal);
    if version.is_empty() {
        version_in(own_id(model_id), decimal)
    } else {
        version
    }
}

/// The first version in `text`, such as `[5, 5]` for `claude-opus-5-5` and `[2, 1]` for
/// `MiniMax-M2.1`. Dates, build numbers, and sizes such as `35B` or `1M` are no versions. With
/// `decimal`, the parts after the first compare as decimals, so 4.20 comes before 4.7.
fn version_in(text: &str, decimal: bool) -> Vec<u64> {
    let bytes = text.as_bytes();
    let digits_end = |start: usize| {
        bytes[start..]
            .iter()
            .position(|byte| !byte.is_ascii_digit())
            .map_or(bytes.len(), |length| start + length)
    };
    let mut start = 0;
    while let Some(offset) = bytes[start..].iter().position(u8::is_ascii_digit) {
        start += offset;
        let mut parts = Vec::new();
        let mut part_start = start;
        loop {
            let end = digits_end(part_start);
            let digits = &text[part_start..end];
            let longest = if parts.is_empty() {
                MAX_MAJOR_DIGITS
            } else {
                MAX_MINOR_DIGITS
            };
            if digits.len() > longest || is_size_unit(bytes, end) {
                break;
            }
            let value: u64 = digits.parse().unwrap_or_default();
            parts.push(if decimal && !parts.is_empty() && digits.len() == 1 {
                value * 10
            } else {
                value
            });
            let continues = matches!(bytes.get(end), Some(b'.' | b'-'))
                && bytes.get(end + 1).is_some_and(u8::is_ascii_digit);
            if parts.len() == MAX_VERSION_PARTS || !continues {
                break;
            }
            part_start = end + 1;
        }
        if !parts.is_empty() {
            return parts;
        }
        start = digits_end(start);
    }
    Vec::new()
}

/// Whether the number that ends at `end` counts parameters or tokens, as `35B`, `8x7B`, `1M`, and
/// `200k` do.
fn is_size_unit(bytes: &[u8], end: usize) -> bool {
    bytes.get(end).is_some_and(|unit| {
        matches!(unit.to_ascii_lowercase(), b'b' | b'm' | b'k' | b'x')
            && !bytes.get(end + 1).is_some_and(u8::is_ascii_alphabetic)
    })
}

/// The part of a model id after the upstream providers it is routed through.
fn own_id(model_id: &str) -> &str {
    model_id.rsplit('/').next().unwrap_or(model_id)
}

fn model_words(model: &ProviderModel) -> Vec<String> {
    words(&format!(
        "{} {}",
        own_id(model.id.as_str()),
        model.display_name
    ))
}

/// The lowercase alphanumeric words of `text`.
fn words(text: &str) -> Vec<String> {
    text.to_ascii_lowercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// The name of the line `line`, such as `Opus` for `opus`, as its built-in agent shows it.
pub fn line_display_name(line: &str) -> String {
    let mut characters = line.chars();
    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}

/// The short name of the model `model_id` that the catalog of `family_id` calls `display_name`.
///
/// A model of a known line is named by its line and version, without its company's brand, so
/// `Claude Opus 5.5`, `GPT-6-Luna`, and `Gemini 4 Neon` read `Opus 5.5`, `Luna 6`, and `Neon 4`; a
/// version the name leaves out comes from the id. Another OpenAI model drops `GPT` only when a
/// name remains, so `GPT-5.3 Codex` reads `Codex 5.3` while `GPT-5.4 mini` stays whole. Any other
/// model keeps the name its company gives it. Naming a short name again changes nothing.
pub fn short_model_name(family_id: &str, model_id: &str, display_name: &str) -> String {
    let display_name = if display_name.trim().contains(char::is_whitespace) {
        display_name
    } else {
        own_id(display_name)
    };
    let spaced = display_name.replace('-', " ");
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    let Some(company) = model_company(family_company(family_id), model_id, display_name) else {
        return version_last(&tokens);
    };
    if let Some(name) = line_model_name(company, model_id, display_name, &tokens) {
        return name;
    }
    if company.id == "openai" {
        return openai_model_name(model_id, &tokens);
    }
    version_last(&tokens)
}

fn line_model_name(
    company: &ModelCompany,
    model_id: &str,
    display_name: &str,
    tokens: &[&str],
) -> Option<String> {
    let has_version = !model_version(model_id, display_name, false).is_empty();
    let all_words = words(&format!("{} {display_name}", own_id(model_id)));
    let line = company.all_lines().find(|line| {
        tokens.iter().any(|token| token_word(token) == *line)
            && company.runs_line(line, &all_words, has_version)
    })?;
    let mut rest: Vec<&str> = tokens
        .iter()
        .copied()
        .filter(|token| {
            let word = token_word(token);
            word != line && !company.brands.contains(&word)
        })
        .collect();
    let version = take_version(&mut rest).or_else(|| {
        let parts = version_in(own_id(model_id), false);
        (!parts.is_empty()).then(|| {
            parts
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(".")
        })
    });
    let mut name = line_display_name(line);
    for part in version.iter().map(String::as_str).chain(rest) {
        name.push(' ');
        name.push_str(part);
    }
    Some(name)
}

/// Removes the first version from `tokens` and returns it, joining one split at its dots, such as
/// `5 5`.
fn take_version(tokens: &mut Vec<&str>) -> Option<String> {
    let start = tokens
        .iter()
        .position(|token| is_version_token(token) && major_digits(token) <= MAX_MAJOR_DIGITS)?;
    let mut end = start + 1;
    if !tokens[start].contains('.') {
        while end < tokens.len()
            && end - start < MAX_VERSION_PARTS
            && tokens[end].len() <= MAX_MINOR_DIGITS
            && tokens[end].bytes().all(|byte| byte.is_ascii_digit())
        {
            end += 1;
        }
    }
    Some(tokens.drain(start..end).collect::<Vec<_>>().join("."))
}

fn openai_model_name(model_id: &str, tokens: &[&str]) -> String {
    let is_gpt = |token: &str| token.eq_ignore_ascii_case("gpt");
    let unbranded = match tokens {
        [first, rest @ ..] if is_gpt(first) => rest,
        all => all,
    };
    let names_nothing = |tokens: &[&str]| {
        tokens
            .iter()
            .all(|token| TABLE.size_words.contains(&token_word(token)))
    };
    if let [version, rest @ ..] = unbranded
        && is_version_token(version)
    {
        return if !names_nothing(rest) {
            format!("{} {version}", rest.join(" "))
        } else {
            ["GPT", version]
                .into_iter()
                .chain(rest.iter().copied())
                .collect::<Vec<_>>()
                .join(" ")
        };
    }
    if let [rest @ .., version] = unbranded
        && is_version_token(version)
        && names_nothing(rest)
        && words(own_id(model_id)).iter().any(|word| word == "gpt")
    {
        return ["GPT", version]
            .into_iter()
            .chain(rest.iter().copied())
            .collect::<Vec<_>>()
            .join(" ");
    }
    tokens.join(" ")
}

/// `tokens` as one name, with a version that leads it moved to its end.
fn version_last(tokens: &[&str]) -> String {
    match tokens {
        [version, rest @ ..] if is_version_token(version) && !rest.is_empty() => {
            format!("{} {version}", rest.join(" "))
        }
        all => all.join(" "),
    }
}

/// The lowercase word a token holds, without the punctuation around it.
fn token_word(token: &str) -> String {
    token
        .trim_matches(|character: char| !character.is_alphanumeric())
        .to_lowercase()
}

fn is_version_token(token: &str) -> bool {
    token.starts_with(|character: char| character.is_ascii_digit())
        && token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
}

fn major_digits(token: &str) -> usize {
    token.bytes().take_while(u8::is_ascii_digit).count()
}

/// The name of the built-in agent that always runs the model `model_id`, which the catalog of
/// `family_id` calls `display_name`: its short name, followed by the provider when the provider
/// does not make the model, such as `Opus 5.5 Copilot`, since each name belongs to one agent.
/// Naming an agent's own name again changes nothing.
pub fn agent_model_name(family_id: &str, model_id: &str, display_name: &str) -> String {
    let native = family_company(family_id);
    let made_elsewhere = native.is_none_or(|native| {
        model_company(Some(native), model_id, display_name)
            .is_some_and(|company| company.id != native.id)
    });
    let Some(suffix) = provider_agent_suffix(family_id).filter(|_| made_elsewhere) else {
        return short_model_name(family_id, model_id, display_name);
    };
    let trimmed = display_name.trim();
    if model_upstream(model_id)
        .is_some_and(|upstream| trimmed.ends_with(&format!(" {upstream} {suffix}")))
    {
        return trimmed.to_string();
    }
    let bare = trimmed
        .len()
        .checked_sub(suffix.len())
        .filter(|start| trimmed.is_char_boundary(*start))
        .map(|start| trimmed.split_at(start))
        .filter(|(before, tail)| tail.eq_ignore_ascii_case(suffix) && before.ends_with(' '))
        .map_or(trimmed, |(before, _)| before);
    let name = short_model_name(family_id, model_id, bare);
    if name.is_empty() {
        name
    } else {
        format!("{name} {suffix}")
    }
}

/// The name of the agent of `model_id` when another model already holds its [`agent_model_name`],
/// as one model offered by several upstream providers does: the name with the upstream provider,
/// such as `Opus 5.5 openrouter OpenCode`, or `None` for a model without one.
pub fn upstream_agent_model_name(
    family_id: &str,
    model_id: &str,
    display_name: &str,
) -> Option<String> {
    let upstream = model_upstream(model_id)?;
    let suffix = provider_agent_suffix(family_id)?;
    let name = agent_model_name(family_id, model_id, display_name);
    let bare = name.strip_suffix(suffix)?;
    Some(format!("{bare}{upstream} {suffix}"))
}

/// The upstream provider a model id such as `openrouter/anthropic/claude-opus-5.5` is routed
/// through.
pub fn model_upstream(model_id: &str) -> Option<&str> {
    model_id.split_once('/').map(|(upstream, _)| upstream)
}

/// Whether the model `model_id` named `display_name` is only another way to ask for a line of
/// `family_id`, such as the `opus` alias or a Helium without a version, so the line's agent
/// already runs it.
pub fn is_line_alias(family_id: &str, model_id: &str, display_name: &str) -> bool {
    is_family_line(family_id, model_id)
        || is_family_line(
            family_id,
            &short_model_name(family_id, model_id, display_name),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Cases {
        names: Vec<NameCase>,
        newest: Vec<NewestCase>,
        aliases: Vec<AliasCase>,
    }

    #[derive(Deserialize)]
    struct NameCase {
        family: String,
        id: String,
        name: String,
        short: String,
        agent: String,
    }

    #[derive(Deserialize)]
    struct NewestCase {
        family: String,
        line: String,
        models: Vec<(String, String)>,
        newest: Option<String>,
    }

    #[derive(Deserialize)]
    struct AliasCase {
        family: String,
        id: String,
        name: String,
        alias: bool,
    }

    fn cases() -> Cases {
        serde_json::from_str(include_str!(
            "../../../apps/client/test-fixtures/chat-model-names.json"
        ))
        .expect("the shared model name cases are valid")
    }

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

    #[test]
    fn models_get_the_short_name_people_tag_them_by_and_keep_it_when_named_again() {
        for case in cases().names {
            let short = short_model_name(&case.family, &case.id, &case.name);
            assert_eq!(short, case.short, "{} {}", case.family, case.name);
            assert_eq!(short_model_name(&case.family, &case.id, &short), case.short);
            let agent = agent_model_name(&case.family, &case.id, &case.name);
            assert_eq!(agent, case.agent, "{} {}", case.family, case.name);
            assert_eq!(agent_model_name(&case.family, &case.id, &agent), case.agent);
        }
    }

    #[test]
    fn a_line_resolves_to_its_newest_plain_model() {
        for case in cases().newest {
            let models: Vec<_> = case
                .models
                .iter()
                .map(|(id, name)| model(id, name))
                .collect();
            let newest = newest_model_of_line(&case.family, &case.line, &models);
            assert_eq!(
                newest.as_ref().map(ModelId::as_str),
                case.newest.as_deref(),
                "{} {}",
                case.family,
                case.line
            );
        }
    }

    #[test]
    fn a_model_named_only_by_its_line_is_run_by_the_line_agent() {
        for case in cases().aliases {
            assert_eq!(
                is_line_alias(&case.family, &case.id, &case.name),
                case.alias,
                "{} {}",
                case.family,
                case.id
            );
        }
    }

    #[test]
    fn a_name_two_upstream_providers_share_adds_the_upstream() {
        for (id, name) in [
            (
                "openrouter/anthropic/claude-opus-5.5",
                "Opus 5.5 openrouter OpenCode",
            ),
            ("anthropic/claude-opus-5.5", "Opus 5.5 anthropic OpenCode"),
        ] {
            let upstream = upstream_agent_model_name("opencode", id, "Claude Opus 5.5");
            assert_eq!(upstream.as_deref(), Some(name));
            assert_eq!(agent_model_name("opencode", id, name), name);
        }
        assert_eq!(
            upstream_agent_model_name("github", "claude-opus-5.5", "Claude Opus 5.5"),
            None
        );
    }

    #[test]
    fn a_line_is_offered_by_the_catalog_and_by_every_account_before_one_loads() {
        assert_eq!(
            offered_lines("claude", &[]),
            ["fable", "opus", "sonnet", "haiku"]
        );
        assert!(offered_lines("google", &[]).is_empty());
        assert_eq!(offered_lines("grok", &[]), ["grok"]);
        assert!(offered_lines("github", &[]).is_empty());
        let google = [
            model("gemini-4-hydrogen", "Gemini 4 Hydrogen"),
            model("gemini-5-krypton", "Gemini 5 Krypton"),
            model("gemini-4-neon", "Gemini 4 Neon"),
            model("claude-opus-5-5", "Claude Opus 5.5"),
        ];
        assert_eq!(
            offered_lines("google", &google),
            ["neon", "hydrogen", "krypton"]
        );
        assert!(line_starts_off("google", "hydrogen") && !line_starts_off("google", "krypton"));
        let small_plan = [model("gpt-6-luna", "GPT-6 Luna")];
        assert_eq!(offered_lines("codex", &small_plan), ["luna"]);
    }

    #[test]
    fn released_lines_are_known_names_and_unreleased_ones_are_free() {
        assert!(is_model_line("Opus") && is_model_line("sol") && is_model_line("Neon"));
        assert!(!is_model_line("gpt-5.6-sol") && !is_model_line("Krypton"));
        assert!(is_family_line("google", "Krypton") && !is_family_line("claude", "sol"));
        assert_eq!(line_display_name("sol"), "Sol");
    }

    #[test]
    fn a_version_is_neither_a_date_nor_a_size() {
        for (text, version) in [
            ("claude-opus-5-5-medium", vec![5, 5]),
            ("claude-haiku-4-5-20251001", vec![4, 5]),
            ("Mistral Large 2411", vec![]),
            ("gpt-5-2025-08-07", vec![5]),
            ("MiniMax-M2.1", vec![2, 1]),
            ("Qwen4 35B-A3B", vec![4]),
            ("GPT-OSS 120B", vec![]),
            ("Mixtral 8x7B", vec![]),
            ("Gemma 3 27b", vec![3]),
            ("Opus 1M 5.5", vec![5, 5]),
            ("Composer", vec![]),
        ] {
            assert_eq!(version_in(text, false), version, "{text}");
        }
        assert!(version_in("Grok 4.20", true) < version_in("Grok 4.7", true));
        assert!(version_in("Grok 4.20", true) < version_in("Grok 4.3", true));
    }
}
