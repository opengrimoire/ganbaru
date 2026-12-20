//! An immutable index of every place one search session can find, and the search over it.
//!
//! Only places a tab can land on are results: project views, Chat channels, and Notes pages and databases. Groups,
//! projects, folders, and the pages above a subpage form each result's route, and a query may name a result through
//! its route as well as its title. Ranking adds four signals: how well the query matches the title and the route, how
//! often and how recently the place was used (frecency), what the person picked before for the same typed text, and
//! small priors by kind. Archived or inactive places and deeply nested ones rank a little lower. A word of the query
//! that no place contains may match with a typo instead.

use crate::fold::{FoldedText, fold_tokens};
use crate::matcher::QueryToken;
use crate::places::{ClientPlace, ContentView, NotesPlaces, PlaceKey, PlaceKind, PlaceWeight};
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

/// A token matched only in the route counts this much of a title match.
const ROUTE_MATCH_WEIGHT: f64 = 0.45;
/// Each step further up the route takes this much off a route match, so the nearest holder wins.
const ROUTE_DISTANCE_PENALTY: f64 = 0.02;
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
    /// Places the person picked before for this typed text, with how strongly.
    #[serde(default)]
    pub boosts: Vec<PlaceWeight>,
    /// Keys of the places the person searched for last, newest first, which an empty query lists.
    #[serde(default)]
    pub recents: Vec<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// One place on the route to a result.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteSegment {
    pub key: String,
    pub kind: PlaceKind,
    pub title: String,
    /// UTF-16 ranges of the title that the query matched.
    pub highlights: Vec<[u32; 2]>,
}

/// One place a search found.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub key: String,
    pub kind: PlaceKind,
    pub id: String,
    pub title: String,
    /// The places that hold it, outermost first.
    pub route: Vec<RouteSegment>,
    /// The project it belongs to.
    pub project_id: Option<String>,
    /// UTF-16 ranges of the title that the query matched.
    pub highlights: Vec<[u32; 2]>,
    pub dimmed: bool,
}

/// What a search returns.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub results: Vec<SearchResult>,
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

/// Where a token matched a result: its own title, or the route place at this index, with the score it earned.
struct TokenHit {
    place: usize,
    score: f64,
}

impl NavigationIndex {
    /// Build the index. Notes places of a project the client did not list stay out, so the search shows only what the
    /// person can reach in the sidebar. A project's Notes places hang from its Notes view when it has one, a subpage
    /// whose parent page is missing hangs from its folder or project, and a database whose page is missing stays out.
    pub fn build(client: &[ClientPlace], notes: &NotesPlaces, frecency: &[PlaceWeight]) -> Self {
        let mut pending: Vec<PendingPlace> = Vec::with_capacity(
            client.len() + notes.folders.len() + notes.pages.len() + notes.databases.len(),
        );
        let mut notes_views: HashMap<&str, PlaceKey> = HashMap::new();
        for place in client
            .iter()
            .filter(|place| place.kind.is_client_supplied())
        {
            if place.kind == PlaceKind::View
                && place.hosts == Some(ContentView::Notes)
                && let Some(project) = place
                    .parent
                    .as_deref()
                    .and_then(|key| key.strip_prefix("project:"))
            {
                notes_views
                    .entry(project)
                    .or_insert_with(|| PlaceKey::new(PlaceKind::View, &place.id));
            }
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
        let project_parents = |project_id: Option<&str>| -> Vec<PlaceKey> {
            let Some(id) = project_id else {
                return Vec::new();
            };
            notes_views
                .get(id)
                .cloned()
                .into_iter()
                .chain(std::iter::once(PlaceKey::new(PlaceKind::Project, id)))
                .collect()
        };
        for folder in notes
            .folders
            .iter()
            .filter(|folder| listed(&folder.project_id))
        {
            let mut parents: Vec<PlaceKey> = folder
                .parent_folder_id
                .as_deref()
                .map(|id| PlaceKey::new(PlaceKind::Folder, id))
                .into_iter()
                .collect();
            parents.extend(project_parents(folder.project_id.as_deref()));
            pending.push(PendingPlace {
                kind: PlaceKind::Folder,
                id: folder.id.clone(),
                title: folder.name.clone(),
                dimmed: false,
                parents,
            });
        }
        let mut page_ids: HashSet<&str> = HashSet::new();
        for page in notes.pages.iter().filter(|page| listed(&page.project_id)) {
            let mut parents = Vec::with_capacity(4);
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
            parents.extend(project_parents(page.project_id.as_deref()));
            page_ids.insert(page.id.as_str());
            pending.push(PendingPlace {
                kind: PlaceKind::Page,
                id: page.id.clone(),
                title: notes.shown_title(&page.title),
                dimmed: false,
                parents,
            });
        }
        for database in notes
            .databases
            .iter()
            .filter(|database| page_ids.contains(database.page_id.as_str()))
        {
            pending.push(PendingPlace {
                kind: PlaceKind::Database,
                id: database.id.clone(),
                title: notes.shown_title(&database.title),
                dimmed: false,
                parents: vec![PlaceKey::new(PlaceKind::Page, &database.page_id)],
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
            let mut dimmed = false;
            let mut cursor = Some(position);
            while let Some(current) = cursor {
                let place = &index.places[current];
                if place.kind == PlaceKind::Project && project.is_none() {
                    project = Some(current);
                }
                dimmed |= place.dimmed;
                cursor = place.parent;
                if cursor.is_some() {
                    depth += 1;
                }
            }
            let place = &mut index.places[position];
            place.depth = depth;
            place.project = project;
            place.dimmed = dimmed;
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

    /// Run a search. An empty query lists the request's recents.
    pub fn search(&self, request: &SearchRequest) -> SearchResults {
        let limit = request
            .limit
            .unwrap_or(DEFAULT_RESULT_LIMIT)
            .clamp(1, MAX_RESULT_LIMIT);
        let tokens = fold_tokens(&request.query, MAX_QUERY_CHARS, MAX_QUERY_TOKENS);
        let results = if tokens.is_empty() {
            self.recents(&request.recents, limit)
                .into_iter()
                .map(|position| self.result(position, &[]))
                .collect()
        } else {
            let boosts: HashMap<&str, f64> = request
                .boosts
                .iter()
                .filter(|entry| entry.weight.is_finite() && entry.weight > 0.0)
                .map(|entry| (entry.key.as_str(), entry.weight))
                .collect();
            let (tokens, title_scores) = self.score_tokens(tokens);
            self.matches(&tokens, &title_scores, &boosts, limit)
                .into_iter()
                .map(|position| {
                    let hits = self.token_hits(position, &tokens);
                    self.result(position, &self.hit_positions(&tokens, &hits))
                })
                .collect()
        };
        SearchResults { results }
    }

    /// The ids of every destination the query finds, best first. A query without words keeps them all in order.
    pub(crate) fn matching_ids(&self, query: &str) -> Vec<String> {
        let tokens = fold_tokens(query, MAX_QUERY_CHARS, MAX_QUERY_TOKENS);
        let found: Vec<usize> = if tokens.is_empty() {
            self.destinations().map(|(position, _)| position).collect()
        } else {
            let (tokens, title_scores) = self.score_tokens(tokens);
            self.matches(&tokens, &title_scores, &HashMap::new(), self.places.len())
        };
        found
            .into_iter()
            .map(|position| self.places[position].id.clone())
            .collect()
    }

    fn score_tokens(&self, tokens: Vec<Vec<char>>) -> (Vec<QueryToken>, Vec<Vec<Option<f64>>>) {
        tokens
            .into_iter()
            .map(|token| self.score_titles(token))
            .unzip()
    }

    fn destinations(&self) -> impl Iterator<Item = (usize, &IndexedPlace)> {
        self.places
            .iter()
            .enumerate()
            .filter(|(_, place)| place.kind.is_destination())
    }

    /// The places `keys` names, in order and once each. Keys of places that are gone or no tab lands on are skipped.
    fn recents(&self, keys: &[String], limit: usize) -> Vec<usize> {
        let mut seen = HashSet::new();
        keys.iter()
            .filter_map(|key| self.by_key.get(&PlaceKey::from_raw(key)).copied())
            .filter(|&position| self.places[position].kind.is_destination())
            .filter(|&position| seen.insert(position))
            .take(limit)
            .collect()
    }

    /// Score a token against every title, allowing typos when no title contains it.
    fn score_titles(&self, chars: Vec<char>) -> (QueryToken, Vec<Option<f64>>) {
        let token = QueryToken::exact(chars);
        let mut contained = false;
        let scores: Vec<Option<f64>> = self
            .places
            .iter()
            .map(|place| {
                let found = token.find(&place.folded)?;
                contained |= found.is_contained();
                Some(found.score)
            })
            .collect();
        let corrected = if contained { None } else { token.with_typos() };
        let Some(token) = corrected else {
            return (token, scores);
        };
        let scores = self
            .places
            .iter()
            .zip(scores)
            .map(|(place, typed)| {
                let corrected = token.find_corrected(&place.folded);
                typed
                    .into_iter()
                    .chain(corrected.map(|found| found.score))
                    .max_by(f64::total_cmp)
            })
            .collect();
        (token, scores)
    }

    fn matches(
        &self,
        tokens: &[QueryToken],
        title_scores: &[Vec<Option<f64>>],
        boosts: &HashMap<&str, f64>,
        limit: usize,
    ) -> Vec<usize> {
        let phrase: Vec<char> = join_tokens(tokens);
        let mut scored: Vec<(usize, f64)> = Vec::new();
        for (position, place) in self.destinations() {
            let Some(relevance) = self.relevance(position, title_scores) else {
                continue;
            };
            let mut rank = relevance * RELEVANCE_WEIGHT;
            let title = place.folded.chars();
            let name = &title[place.folded.name_start()..];
            if title == phrase.as_slice() || name == phrase.as_slice() {
                rank += EXACT_TITLE_BONUS;
            } else if title.starts_with(&phrase) || name.starts_with(&phrase) {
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
        Self::keep_best(&mut scored, limit);
        scored.into_iter().map(|(position, _)| position).collect()
    }

    /// The mean token score of a place, with tokens found only in its route weighted down by how far up they matched;
    /// `None` unless every token matches the title or the route.
    fn relevance(&self, position: usize, title_scores: &[Vec<Option<f64>>]) -> Option<f64> {
        let mut total = 0.0;
        for scores in title_scores {
            if let Some(score) = scores[position] {
                total += score;
                continue;
            }
            total += self
                .ancestors(position)
                .enumerate()
                .filter_map(|(distance, ancestor)| {
                    scores[ancestor].map(|score| {
                        score * ROUTE_MATCH_WEIGHT - ROUTE_DISTANCE_PENALTY * distance as f64
                    })
                })
                .max_by(f64::total_cmp)?;
        }
        Some(total / title_scores.len() as f64)
    }

    /// The places above `position`, nearest first.
    fn ancestors(&self, position: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.places[position].parent, |&current| {
            self.places[current].parent
        })
    }

    /// Where each token matched: the title when it can, otherwise the nearest route place that scores best.
    fn token_hits(&self, position: usize, tokens: &[QueryToken]) -> Vec<Option<TokenHit>> {
        tokens
            .iter()
            .map(|token| {
                if let Some(found) = token.find(&self.places[position].folded) {
                    return Some(TokenHit {
                        place: position,
                        score: found.score,
                    });
                }
                self.ancestors(position)
                    .enumerate()
                    .filter_map(|(distance, ancestor)| {
                        token
                            .find(&self.places[ancestor].folded)
                            .map(|found| TokenHit {
                                place: ancestor,
                                score: found.score - ROUTE_DISTANCE_PENALTY * distance as f64,
                            })
                    })
                    .max_by(|left, right| left.score.total_cmp(&right.score))
            })
            .collect()
    }

    /// The folded positions each place matched, keyed by place.
    fn hit_positions(
        &self,
        tokens: &[QueryToken],
        hits: &[Option<TokenHit>],
    ) -> Vec<(usize, Vec<usize>)> {
        let mut positions: Vec<(usize, Vec<usize>)> = Vec::new();
        for (token, hit) in tokens.iter().zip(hits) {
            let Some(hit) = hit else {
                continue;
            };
            let Some(found) = token.find(&self.places[hit.place].folded) else {
                continue;
            };
            match positions.iter_mut().find(|(place, _)| *place == hit.place) {
                Some((_, existing)) => existing.extend(found.positions),
                None => positions.push((hit.place, found.positions)),
            }
        }
        for (_, list) in &mut positions {
            list.sort_unstable();
            list.dedup();
        }
        positions
    }

    /// Keep the `limit` highest scores, best first; ties keep the order the places came in, which is the sidebar order.
    fn keep_best(scored: &mut Vec<(usize, f64)>, limit: usize) {
        let compare = |left: &(usize, f64), right: &(usize, f64)| -> Ordering {
            right.1.total_cmp(&left.1).then(left.0.cmp(&right.0))
        };
        if scored.len() > limit {
            scored.select_nth_unstable_by(limit - 1, compare);
            scored.truncate(limit);
        }
        scored.sort_by(compare);
    }

    fn highlights(&self, place: usize, matched: &[(usize, Vec<usize>)]) -> Vec<[u32; 2]> {
        matched
            .iter()
            .find(|(candidate, _)| *candidate == place)
            .map(|(_, positions)| self.places[place].folded.source_ranges(positions))
            .unwrap_or_default()
    }

    fn result(&self, position: usize, matched: &[(usize, Vec<usize>)]) -> SearchResult {
        let place = &self.places[position];
        let mut route: Vec<RouteSegment> = self
            .ancestors(position)
            .map(|ancestor| {
                let holder = &self.places[ancestor];
                RouteSegment {
                    key: holder.key.to_string(),
                    kind: holder.kind,
                    title: holder.title.clone(),
                    highlights: self.highlights(ancestor, matched),
                }
            })
            .collect();
        route.reverse();
        SearchResult {
            key: place.key.to_string(),
            kind: place.kind,
            id: place.id.clone(),
            title: place.title.clone(),
            route,
            project_id: place.project.map(|project| self.places[project].id.clone()),
            highlights: self.highlights(position, matched),
            dimmed: place.dimmed,
        }
    }
}

fn join_tokens(tokens: &[QueryToken]) -> Vec<char> {
    let mut phrase = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 {
            phrase.push(' ');
        }
        phrase.extend_from_slice(&token.chars);
    }
    phrase
}

/// A small lead for views, so naming a project lists its views before every note inside it.
fn kind_prior(kind: PlaceKind) -> f64 {
    match kind {
        PlaceKind::App | PlaceKind::View => 1.0,
        PlaceKind::Channel => 0.4,
        PlaceKind::Database => 0.2,
        PlaceKind::Group | PlaceKind::Project | PlaceKind::Folder | PlaceKind::Page => 0.0,
    }
}

#[cfg(test)]
mod tests;
