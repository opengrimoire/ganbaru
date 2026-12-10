//! An immutable index of every place one search session can find, and the search over it.
//!
//! Ranking adds four signals: how well the query matches the place's title and the titles above it, how often and how
//! recently the place was used (frecency), what the person picked before for the same typed text, and small priors by
//! kind. Archived or inactive places and deeply nested ones rank a little lower.

use crate::fold::{FoldedText, fold_tokens};
use crate::matcher::match_token;
use crate::places::{ClientPlace, NotesPlaces, PlaceKey, PlaceKind, PlaceWeight};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Folded characters kept from a title; matching ignores the rest.
const MAX_TITLE_CHARS: usize = 256;
/// Folded characters and tokens kept from a query.
const MAX_QUERY_CHARS: usize = 128;
const MAX_QUERY_TOKENS: usize = 8;
/// Parents followed from any place; a longer chain is treated as a cycle and cut.
const MAX_DEPTH: usize = 64;
/// Results returned when a request names no limit, and the most it may ask for.
pub const DEFAULT_RESULT_LIMIT: usize = 30;
pub const MAX_RESULT_LIMIT: usize = 200;

/// A token matched only in a title above the place counts this much of a title match.
const PATH_MATCH_WEIGHT: f64 = 0.45;
const RELEVANCE_WEIGHT: f64 = 10.0;
/// The title is the whole query.
const EXACT_TITLE_BONUS: f64 = 4.0;
/// The title starts with the whole query, spaces included.
const PHRASE_PREFIX_BONUS: f64 = 2.0;
const FRECENCY_WEIGHT: f64 = 1.2;
const BOOST_WEIGHT: f64 = 2.5;
const DIMMED_PENALTY: f64 = 3.0;
const DEPTH_PENALTY: f64 = 0.08;

/// A search over one session's index.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    pub query: String,
    /// Key of the place to search inside; results are the places below it.
    #[serde(default)]
    pub scope: Option<String>,
    /// Places the person picked before for this typed text, with how strongly.
    #[serde(default)]
    pub boosts: Vec<PlaceWeight>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// One place a search found.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub key: String,
    pub kind: PlaceKind,
    pub id: String,
    pub title: String,
    /// Titles of the places above it, outermost first, stopping below the scope.
    pub path: Vec<String>,
    /// The project it belongs to, itself for a project.
    pub project_id: Option<String>,
    /// UTF-16 ranges of the title that the query matched.
    pub highlights: Vec<[u32; 2]>,
    pub dimmed: bool,
    pub has_children: bool,
}

/// What a search returns.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub results: Vec<SearchResult>,
    /// The requested scope is not in the index anymore.
    pub scope_missing: bool,
}

#[derive(Debug)]
struct IndexedPlace {
    kind: PlaceKind,
    id: String,
    key: PlaceKey,
    title: String,
    folded: FoldedText,
    parent: Option<usize>,
    project: Option<usize>,
    depth: usize,
    dimmed: bool,
    frecency: f64,
    child_count: usize,
}

/// Every place one session can find, with parents resolved and frecency attached.
#[derive(Debug, Default)]
pub struct NavigationIndex {
    places: Vec<IndexedPlace>,
    by_key: HashMap<PlaceKey, usize>,
}

/// A place before its parent is resolved, with the keys it may hang from in order of preference.
struct PendingPlace {
    kind: PlaceKind,
    id: String,
    title: String,
    dimmed: bool,
    parents: Vec<PlaceKey>,
}

impl NavigationIndex {
    /// Build the index. Notes places of a project the client did not list stay out, so the search shows only what the
    /// person can reach in the sidebar; a subpage whose parent page is missing hangs from its folder or project.
    pub fn build(client: &[ClientPlace], notes: &NotesPlaces, frecency: &[PlaceWeight]) -> Self {
        let mut pending: Vec<PendingPlace> =
            Vec::with_capacity(client.len() + notes.folders.len() + notes.pages.len());
        for place in client
            .iter()
            .filter(|place| place.kind.is_client_supplied())
        {
            pending.push(PendingPlace {
                kind: place.kind,
                id: place.id.clone(),
                title: place.title.clone(),
                dimmed: place.dimmed,
                parents: place
                    .parent
                    .iter()
                    .map(|key| PlaceKey::from_raw(key))
                    .collect(),
            });
        }
        let projects: HashSet<&str> = client
            .iter()
            .filter(|place| place.kind == PlaceKind::Project)
            .map(|place| place.id.as_str())
            .collect();
        let listed = |project_id: &Option<String>| {
            project_id.as_deref().is_none_or(|id| projects.contains(id))
        };
        for folder in notes
            .folders
            .iter()
            .filter(|folder| listed(&folder.project_id))
        {
            let mut parents = Vec::with_capacity(2);
            parents.extend(
                folder
                    .parent_folder_id
                    .as_deref()
                    .map(|id| PlaceKey::new(PlaceKind::Folder, id)),
            );
            parents.extend(
                folder
                    .project_id
                    .as_deref()
                    .map(|id| PlaceKey::new(PlaceKind::Project, id)),
            );
            pending.push(PendingPlace {
                kind: PlaceKind::Folder,
                id: folder.id.clone(),
                title: folder.name.clone(),
                dimmed: false,
                parents,
            });
        }
        for page in notes.pages.iter().filter(|page| listed(&page.project_id)) {
            let mut parents = Vec::with_capacity(3);
            parents.extend(
                page.parent_page_id
                    .as_deref()
                    .map(|id| PlaceKey::new(PlaceKind::Page, id)),
            );
            parents.extend(
                page.folder_id
                    .as_deref()
                    .map(|id| PlaceKey::new(PlaceKind::Folder, id)),
            );
            parents.extend(
                page.project_id
                    .as_deref()
                    .map(|id| PlaceKey::new(PlaceKind::Project, id)),
            );
            pending.push(PendingPlace {
                kind: PlaceKind::Page,
                id: page.id.clone(),
                title: page.title.clone(),
                dimmed: false,
                parents,
            });
        }
        let weights: HashMap<&str, f64> = frecency
            .iter()
            .filter(|entry| entry.weight.is_finite() && entry.weight > 0.0)
            .map(|entry| (entry.key.as_str(), entry.weight))
            .collect();
        Self::resolve(pending, &weights)
    }

    fn resolve(pending: Vec<PendingPlace>, weights: &HashMap<&str, f64>) -> Self {
        let mut index = Self::default();
        let mut parent_keys: Vec<Vec<PlaceKey>> = Vec::with_capacity(pending.len());
        for place in pending {
            let key = PlaceKey::new(place.kind, &place.id);
            if index.by_key.contains_key(&key) {
                continue;
            }
            index.by_key.insert(key.clone(), index.places.len());
            parent_keys.push(place.parents);
            index.places.push(IndexedPlace {
                kind: place.kind,
                frecency: weights.get(key.as_str()).copied().unwrap_or(0.0),
                folded: FoldedText::new(&place.title, MAX_TITLE_CHARS),
                id: place.id,
                key,
                title: place.title,
                parent: None,
                project: None,
                depth: 0,
                dimmed: place.dimmed,
                child_count: 0,
            });
        }
        for (position, keys) in parent_keys.iter().enumerate() {
            index.places[position].parent = keys
                .iter()
                .filter_map(|key| index.by_key.get(key).copied())
                .find(|&parent| parent != position);
        }
        index.cut_cycles();
        for position in 0..index.places.len() {
            let mut depth = 0;
            let mut project = None;
            let mut cursor = Some(position);
            while let Some(current) = cursor {
                if index.places[current].kind == PlaceKind::Project && project.is_none() {
                    project = Some(current);
                }
                cursor = index.places[current].parent;
                if cursor.is_some() {
                    depth += 1;
                }
            }
            index.places[position].depth = depth;
            index.places[position].project = project;
            if let Some(parent) = index.places[position].parent {
                index.places[parent].child_count += 1;
            }
        }
        index
    }

    /// Detach any place whose parent chain does not reach a root within [`MAX_DEPTH`] steps.
    fn cut_cycles(&mut self) {
        for position in 0..self.places.len() {
            let mut cursor = self.places[position].parent;
            let mut steps = 0;
            while let Some(current) = cursor {
                steps += 1;
                if steps > MAX_DEPTH || current == position {
                    self.places[position].parent = None;
                    break;
                }
                cursor = self.places[current].parent;
            }
        }
    }

    /// How many places the index holds.
    pub fn len(&self) -> usize {
        self.places.len()
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Run a search.
    pub fn search(&self, request: &SearchRequest) -> SearchResults {
        let limit = request
            .limit
            .unwrap_or(DEFAULT_RESULT_LIMIT)
            .clamp(1, MAX_RESULT_LIMIT);
        let scope = match request.scope.as_deref() {
            Some(key) => match self.by_key.get(&PlaceKey::from_raw(key)) {
                Some(&position) => Some(position),
                None => {
                    return SearchResults {
                        results: Vec::new(),
                        scope_missing: true,
                    };
                }
            },
            None => None,
        };
        let boosts: HashMap<&str, f64> = request
            .boosts
            .iter()
            .filter(|entry| entry.weight.is_finite() && entry.weight > 0.0)
            .map(|entry| (entry.key.as_str(), entry.weight))
            .collect();
        let tokens = fold_tokens(&request.query, MAX_QUERY_CHARS, MAX_QUERY_TOKENS);
        let ranked = if tokens.is_empty() {
            match scope {
                Some(scope) => self.children(scope, limit),
                None => self.recent(&boosts, limit),
            }
        } else {
            self.matches(&tokens, scope, &boosts, limit)
        };
        SearchResults {
            results: ranked
                .into_iter()
                .map(|(position, title_positions)| self.result(position, scope, &title_positions))
                .collect(),
            scope_missing: false,
        }
    }

    /// The most used places, for an empty query outside any scope.
    fn recent(&self, boosts: &HashMap<&str, f64>, limit: usize) -> Vec<(usize, Vec<usize>)> {
        let mut scored: Vec<(usize, f64)> = self
            .places
            .iter()
            .enumerate()
            .filter_map(|(position, place)| {
                let weight =
                    place.frecency + boosts.get(place.key.as_str()).copied().unwrap_or(0.0);
                (weight > 0.0).then_some((position, weight))
            })
            .collect();
        self.keep_best(&mut scored, limit);
        scored
            .into_iter()
            .map(|(position, _)| (position, Vec::new()))
            .collect()
    }

    /// The places directly inside a scope, for an empty query: groups, projects, folders, pages, then channels, each by
    /// title, so their numbers stay put while browsing.
    fn children(&self, scope: usize, limit: usize) -> Vec<(usize, Vec<usize>)> {
        let mut children: Vec<usize> = self
            .places
            .iter()
            .enumerate()
            .filter(|(_, place)| place.parent == Some(scope))
            .map(|(position, _)| position)
            .collect();
        children.sort_by(|&left, &right| {
            let (left, right) = (&self.places[left], &self.places[right]);
            browse_rank(left.kind)
                .cmp(&browse_rank(right.kind))
                .then(left.dimmed.cmp(&right.dimmed))
                .then_with(|| left.folded.chars().cmp(right.folded.chars()))
                .then_with(|| left.key.cmp(&right.key))
        });
        children.truncate(limit);
        children
            .into_iter()
            .map(|position| (position, Vec::new()))
            .collect()
    }

    fn matches(
        &self,
        tokens: &[Vec<char>],
        scope: Option<usize>,
        boosts: &HashMap<&str, f64>,
        limit: usize,
    ) -> Vec<(usize, Vec<usize>)> {
        let title_scores: Vec<Vec<Option<f64>>> = tokens
            .iter()
            .map(|token| {
                self.places
                    .iter()
                    .map(|place| match_token(token, &place.folded).map(|found| found.score))
                    .collect()
            })
            .collect();
        let phrase: Vec<char> = join_tokens(tokens);
        let mut scored: Vec<(usize, f64)> = Vec::new();
        for (position, place) in self.places.iter().enumerate() {
            if scope.is_some_and(|scope| !self.is_below(position, scope)) {
                continue;
            }
            let Some(relevance) = self.relevance(position, scope, &title_scores) else {
                continue;
            };
            let mut rank = relevance * RELEVANCE_WEIGHT;
            let title = place.folded.chars();
            if title == phrase.as_slice() {
                rank += EXACT_TITLE_BONUS;
            } else if title.starts_with(&phrase) {
                rank += PHRASE_PREFIX_BONUS;
            }
            rank += FRECENCY_WEIGHT * place.frecency.ln_1p();
            rank += BOOST_WEIGHT
                * boosts
                    .get(place.key.as_str())
                    .copied()
                    .unwrap_or(0.0)
                    .ln_1p();
            rank += kind_prior(place.kind);
            if place.dimmed {
                rank -= DIMMED_PENALTY;
            }
            rank -= DEPTH_PENALTY * place.depth as f64;
            scored.push((position, rank));
        }
        self.keep_best(&mut scored, limit);
        scored
            .into_iter()
            .map(|(position, _)| (position, self.title_positions(position, tokens)))
            .collect()
    }

    /// The mean token score of a place, with tokens found only above it weighted down; `None` unless every token
    /// matches somewhere and at least one matches its own title.
    fn relevance(
        &self,
        position: usize,
        scope: Option<usize>,
        title_scores: &[Vec<Option<f64>>],
    ) -> Option<f64> {
        let mut total = 0.0;
        let mut in_title = false;
        for scores in title_scores {
            if let Some(score) = scores[position] {
                total += score;
                in_title = true;
                continue;
            }
            let mut best: Option<f64> = None;
            let mut cursor = self.places[position].parent;
            while let Some(current) = cursor {
                if Some(current) == scope {
                    break;
                }
                if let Some(score) = scores[current] {
                    best = Some(best.map_or(score, |value: f64| value.max(score)));
                }
                cursor = self.places[current].parent;
            }
            total += best? * PATH_MATCH_WEIGHT;
        }
        in_title.then(|| total / title_scores.len() as f64)
    }

    fn is_below(&self, position: usize, scope: usize) -> bool {
        let mut cursor = self.places[position].parent;
        while let Some(current) = cursor {
            if current == scope {
                return true;
            }
            cursor = self.places[current].parent;
        }
        false
    }

    /// Keep the `limit` highest scores, best first; ties go to the shorter title, then the title, then the key.
    fn keep_best(&self, scored: &mut Vec<(usize, f64)>, limit: usize) {
        let compare = |left: &(usize, f64), right: &(usize, f64)| -> Ordering {
            right.1.total_cmp(&left.1).then_with(|| {
                let (left, right) = (&self.places[left.0], &self.places[right.0]);
                left.folded
                    .chars()
                    .len()
                    .cmp(&right.folded.chars().len())
                    .then_with(|| left.folded.chars().cmp(right.folded.chars()))
                    .then_with(|| left.key.cmp(&right.key))
            })
        };
        if scored.len() > limit {
            scored.select_nth_unstable_by(limit - 1, compare);
            scored.truncate(limit);
        }
        scored.sort_by(compare);
    }

    fn title_positions(&self, position: usize, tokens: &[Vec<char>]) -> Vec<usize> {
        let folded = &self.places[position].folded;
        let mut positions: Vec<usize> = tokens
            .iter()
            .filter_map(|token| match_token(token, folded))
            .flat_map(|found| found.positions)
            .collect();
        positions.sort_unstable();
        positions.dedup();
        positions
    }

    fn result(
        &self,
        position: usize,
        scope: Option<usize>,
        title_positions: &[usize],
    ) -> SearchResult {
        let place = &self.places[position];
        let mut path = Vec::new();
        let mut cursor = place.parent;
        while let Some(current) = cursor {
            if Some(current) == scope {
                break;
            }
            path.push(self.places[current].title.clone());
            cursor = self.places[current].parent;
        }
        path.reverse();
        SearchResult {
            key: place.key.to_string(),
            kind: place.kind,
            id: place.id.clone(),
            title: place.title.clone(),
            path,
            project_id: place.project.map(|project| self.places[project].id.clone()),
            highlights: place.folded.source_ranges(title_positions),
            dimmed: place.dimmed,
            has_children: place.child_count > 0,
        }
    }
}

fn join_tokens(tokens: &[Vec<char>]) -> Vec<char> {
    let mut phrase = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 {
            phrase.push(' ');
        }
        phrase.extend_from_slice(token);
    }
    phrase
}

fn browse_rank(kind: PlaceKind) -> u8 {
    match kind {
        PlaceKind::Kind => 0,
        PlaceKind::Group => 1,
        PlaceKind::Project => 2,
        PlaceKind::Folder => 3,
        PlaceKind::Page => 4,
        PlaceKind::Channel => 5,
    }
}

/// A small lead for broad places, so a few letters reach an app view or a project before a note with the same words.
fn kind_prior(kind: PlaceKind) -> f64 {
    match kind {
        PlaceKind::Kind => 1.5,
        PlaceKind::Group => 0.6,
        PlaceKind::Project => 1.0,
        PlaceKind::Channel => 0.3,
        PlaceKind::Folder => 0.3,
        PlaceKind::Page => 0.0,
    }
}

#[cfg(test)]
mod tests;
