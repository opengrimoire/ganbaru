//! Three-way merge over token ids: a capped Myers diff per side and a diff3 classification of the
//! changed regions. The result never depends on the id values, only on which ids are equal, and
//! swapping the two sides gives the same result.

use std::ops::Range;

use super::AbstainReason;

/// Most tokens one sequence may have between the common prefix and suffix for the search to run.
pub const MAX_MIDDLE_TOKENS: usize = 8 * 1024;
/// Most inserted plus deleted tokens the search looks for. It bounds the search to about
/// `MAX_MIDDLE_TOKENS * MAX_EDIT_DISTANCE` steps and its trace to about
/// `MAX_EDIT_DISTANCE * MAX_EDIT_DISTANCE` positions.
pub const MAX_EDIT_DISTANCE: usize = 512;

/// One changed region: the tokens `base` of the base became the tokens `side` of a side.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Hunk {
    base: Range<usize>,
    side: Range<usize>,
}

/// A hunk with every base position it could have had. Inserting or deleting one of several
/// repeated tokens has no unique position, so the whole range counts as touched.
struct PlacedHunk {
    hunk: Hunk,
    extent: Range<usize>,
}

/// The base range and the output of a group of touching hunks.
struct Region {
    extent: Range<usize>,
    left: Range<usize>,
    right: Range<usize>,
    changed_left: bool,
    changed_right: bool,
}

/// Token ids, and which of them belong to the same unit as the token before. A change to one token
/// of a unit counts as a change to all of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Sequence {
    pub(super) ids: Vec<u32>,
    /// One flag per token. A missing flag means the token starts a unit, so a caller whose tokens
    /// are all whole units leaves this empty.
    pub(super) continues: Vec<bool>,
}

impl Sequence {
    /// Whether `position` is between two tokens of one unit.
    fn inside_unit(&self, position: usize) -> bool {
        self.continues.get(position).copied().unwrap_or(false)
    }

    /// The tokens of each unit, in order.
    pub(super) fn units(&self) -> impl Iterator<Item = &[u32]> {
        let mut start = 0;
        std::iter::from_fn(move || {
            if start >= self.ids.len() {
                return None;
            }
            let mut end = start + 1;
            while self.inside_unit(end) {
                end += 1;
            }
            let unit = self.ids.get(start..end);
            start = end;
            unit
        })
    }
}

/// Merges two token sequences that changed from one base.
///
/// Changes to units that overlap or touch abstain unless both sides turned the same base region
/// into the same tokens.
pub(super) fn merge_ids(
    base_sequence: &Sequence,
    left_sequence: &Sequence,
    right_sequence: &Sequence,
) -> Result<Vec<u32>, AbstainReason> {
    let base = base_sequence.ids.as_slice();
    let left = left_sequence.ids.as_slice();
    let right = right_sequence.ids.as_slice();
    if left == right || right == base {
        return Ok(left.to_vec());
    }
    if left == base {
        return Ok(right.to_vec());
    }
    let mut left_hunks = place_hunks(base, left, diff(base, left)?);
    cover_units(base_sequence, left_sequence, &mut left_hunks);
    let mut right_hunks = place_hunks(base, right, diff(base, right)?);
    cover_units(base_sequence, right_sequence, &mut right_hunks);

    let mut merged = Vec::with_capacity(left.len().max(right.len()));
    let mut cursor = 0;
    for region in regions(&left_hunks, &right_hunks) {
        merged.extend_from_slice(&base[cursor..region.extent.start]);
        let left_tokens = &left[region.left];
        let right_tokens = &right[region.right];
        match (region.changed_left, region.changed_right) {
            (true, true) if left_tokens != right_tokens => return Err(AbstainReason::Overlap),
            (true, _) => merged.extend_from_slice(left_tokens),
            (false, _) => merged.extend_from_slice(right_tokens),
        }
        cursor = region.extent.end;
    }
    merged.extend_from_slice(&base[cursor..]);
    Ok(merged)
}

/// Groups the hunks of both sides whose extents overlap or touch, in base order.
fn regions(left: &[PlacedHunk], right: &[PlacedHunk]) -> Vec<Region> {
    let mut regions: Vec<Region> = Vec::new();
    let (mut next_left, mut next_right) = (0, 0);
    // End of each side's tokens already assigned, as an offset from the base position.
    let (mut left_end, mut right_end) = (Offset::default(), Offset::default());
    loop {
        let starts_left = match (left.get(next_left), right.get(next_right)) {
            (None, None) => return regions,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (Some(a), Some(b)) => a.extent.start <= b.extent.start,
        };
        let mut extent = if starts_left {
            left[next_left].extent.clone()
        } else {
            right[next_right].extent.clone()
        };
        let (left_start, right_start) = (left_end, right_end);
        let (first_left, first_right) = (next_left, next_right);
        loop {
            let absorbed_left = absorb(left, &mut next_left, &mut left_end, &mut extent);
            let absorbed_right = absorb(right, &mut next_right, &mut right_end, &mut extent);
            if !absorbed_left && !absorbed_right {
                break;
            }
        }
        regions.push(Region {
            left: left_start.apply(extent.start)..left_end.apply(extent.end),
            right: right_start.apply(extent.start)..right_end.apply(extent.end),
            changed_left: next_left > first_left,
            changed_right: next_right > first_right,
            extent,
        });
    }
}

/// How many tokens a side gained and lost before a base position outside its hunks.
#[derive(Clone, Copy, Default)]
struct Offset {
    inserted: usize,
    deleted: usize,
}

impl Offset {
    fn apply(self, base: usize) -> usize {
        base + self.inserted - self.deleted
    }
}

/// Moves the next hunks of one side that touch `extent` into it. Returns whether any did.
fn absorb(
    hunks: &[PlacedHunk],
    next: &mut usize,
    offset: &mut Offset,
    extent: &mut Range<usize>,
) -> bool {
    let first = *next;
    while let Some(placed) = hunks
        .get(*next)
        .filter(|placed| placed.extent.start <= extent.end)
    {
        extent.start = extent.start.min(placed.extent.start);
        extent.end = extent.end.max(placed.extent.end);
        offset.inserted += placed.hunk.side.len();
        offset.deleted += placed.hunk.base.len();
        *next += 1;
    }
    *next > first
}

/// Finds the range of equivalent positions of each pure insertion and deletion. A hunk slides only
/// through the matched tokens next to it, so the total work is linear.
fn place_hunks(base: &[u32], side: &[u32], hunks: Vec<Hunk>) -> Vec<PlacedHunk> {
    (0..hunks.len())
        .map(|index| {
            let hunk = &hunks[index];
            let floor = if index == 0 {
                0
            } else {
                hunks[index - 1].base.end
            };
            let ceiling = hunks
                .get(index + 1)
                .map_or(base.len(), |next| next.base.start);
            let room = (hunk.base.start - floor, ceiling - hunk.base.end);
            let (before, after) = if hunk.base.is_empty() {
                slide(side, &hunk.side, room)
            } else if hunk.side.is_empty() {
                slide(base, &hunk.base, room)
            } else {
                (0, 0)
            };
            PlacedHunk {
                extent: hunk.base.start - before..hunk.base.end + after,
                hunk: hunk.clone(),
            }
        })
        .collect()
}

/// Widens each extent until neither end is inside a unit of the base or of the side. An extent that
/// reaches the next hunk stops there: the two touch, so they form one region.
fn cover_units(base: &Sequence, side: &Sequence, hunks: &mut [PlacedHunk]) {
    let mut floor = 0;
    for index in 0..hunks.len() {
        let ceiling = hunks
            .get(index + 1)
            .map_or(base.ids.len(), |next| next.hunk.base.start);
        let PlacedHunk { hunk, extent } = &mut hunks[index];
        // The tokens around the hunk match, so their side positions follow from the hunk's ends.
        while extent.start > floor
            && (base.inside_unit(extent.start)
                || side.inside_unit(hunk.side.start - (hunk.base.start - extent.start)))
        {
            extent.start -= 1;
        }
        while extent.end < ceiling
            && (base.inside_unit(extent.end)
                || side.inside_unit(hunk.side.end + (extent.end - hunk.base.end)))
        {
            extent.end += 1;
        }
        floor = hunk.base.end;
    }
}

/// How many tokens the window `range` of `tokens` can move each way and still select the same
/// change. The neighbors within `room` match the other sequence, so shifting by one is equivalent
/// when the token that enters the window equals the one that leaves it.
fn slide(tokens: &[u32], range: &Range<usize>, room: (usize, usize)) -> (usize, usize) {
    let before = (1..=room.0)
        .take_while(|step| tokens[range.start - step] == tokens[range.end - step])
        .count();
    let after = (0..room.1)
        .take_while(|step| tokens[range.start + step] == tokens[range.end + step])
        .count();
    (before, after)
}

/// The changed regions between two sequences, in order and separated by at least one equal token.
fn diff(base: &[u32], side: &[u32]) -> Result<Vec<Hunk>, AbstainReason> {
    let prefix = common_prefix(base.iter().zip(side));
    let suffix = common_prefix(base[prefix..].iter().rev().zip(side[prefix..].iter().rev()));
    let old = &base[prefix..base.len() - suffix];
    let new = &side[prefix..side.len() - suffix];
    let mut hunks = match (old.is_empty(), new.is_empty()) {
        (true, true) => Vec::new(),
        (false, false) => search(old, new)?,
        _ => vec![Hunk {
            base: 0..old.len(),
            side: 0..new.len(),
        }],
    };
    for hunk in &mut hunks {
        hunk.base = hunk.base.start + prefix..hunk.base.end + prefix;
        hunk.side = hunk.side.start + prefix..hunk.side.end + prefix;
    }
    Ok(hunks)
}

fn common_prefix<'a>(pairs: impl Iterator<Item = (&'a u32, &'a u32)>) -> usize {
    pairs.take_while(|(a, b)| a == b).count()
}

/// Index of diagonal `k` in a row of diagonals `-d..=d` stored with a step of two.
fn row_index(d: isize, k: isize) -> usize {
    (k + d).unsigned_abs() / 2
}

/// The furthest base position of diagonal `k` before following equal tokens, and whether the step
/// to it was an insertion, given the row of the previous distance.
fn step(previous: &[usize], d: isize, k: isize) -> (usize, bool) {
    if d == 0 {
        return (0, false);
    }
    let from = |diagonal: isize| previous[row_index(d - 1, diagonal)];
    if k == -d || (k != d && from(k - 1) < from(k + 1)) {
        (from(k + 1), true)
    } else {
        (from(k - 1) + 1, false)
    }
}

/// Greedy Myers search for a shortest edit script.
fn search(old: &[u32], new: &[u32]) -> Result<Vec<Hunk>, AbstainReason> {
    if old.len() > MAX_MIDDLE_TOKENS || new.len() > MAX_MIDDLE_TOKENS {
        return Err(AbstainReason::TooManyTokens);
    }
    if old.len().abs_diff(new.len()) > MAX_EDIT_DISTANCE {
        return Err(AbstainReason::TooManyEdits);
    }
    let max = MAX_EDIT_DISTANCE.min(old.len() + new.len());
    let mut trace: Vec<Vec<usize>> = Vec::new();
    for distance in 0..=max {
        let d = distance.cast_signed();
        let previous = trace.last().map_or(&[][..], Vec::as_slice);
        let mut row = Vec::with_capacity(distance + 1);
        let mut finished = false;
        for k in (-d..=d).step_by(2) {
            let (mut x, _) = step(previous, d, k);
            // `y` is never negative: a diagonal `k` starts at base position `k` or later.
            let y = x.cast_signed() - k;
            let y = y.unsigned_abs();
            // A position past either end matches nothing and is never on the path that finishes.
            if x <= old.len() && y <= new.len() {
                let matched = common_prefix(old[x..].iter().zip(&new[y..]));
                x += matched;
                finished |= x == old.len() && y + matched == new.len();
            }
            row.push(x);
        }
        trace.push(row);
        if finished {
            return Ok(backtrack(&trace, old.len(), new.len()));
        }
    }
    Err(AbstainReason::TooManyEdits)
}

/// Walks the trace from the end and collects the hunks in order.
fn backtrack(trace: &[Vec<usize>], old_len: usize, new_len: usize) -> Vec<Hunk> {
    let mut hunks: Vec<Hunk> = Vec::new();
    let (mut x, mut y) = (old_len, new_len);
    for distance in (1..trace.len()).rev() {
        let k = x.cast_signed() - y.cast_signed();
        let (start_x, inserted) = step(&trace[distance - 1], distance.cast_signed(), k);
        let start_y = (start_x.cast_signed() - k).unsigned_abs();
        let (from_x, from_y) = if inserted {
            (start_x, start_y - 1)
        } else {
            (start_x - 1, start_y)
        };
        match hunks.last_mut() {
            Some(hunk) if hunk.base.start == start_x && hunk.side.start == start_y => {
                hunk.base.start = from_x;
                hunk.side.start = from_y;
            }
            _ => hunks.push(Hunk {
                base: from_x..start_x,
                side: from_y..start_y,
            }),
        }
        (x, y) = (from_x, from_y);
    }
    hunks.reverse();
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(text: &str) -> Vec<u32> {
        text.chars().map(u32::from).collect()
    }

    fn merge(base: &str, left: &str, right: &str) -> Result<String, AbstainReason> {
        let [base, left, right] = [base, left, right].map(|text| Sequence {
            ids: ids(text),
            continues: Vec::new(),
        });
        merge_sequences(&base, &left, &right)
    }

    /// Merges sequences written as units separated by `|`.
    fn merge_units(base: &str, left: &str, right: &str) -> Result<String, AbstainReason> {
        let [base, left, right] = [base, left, right].map(|text| {
            let mut sequence = Sequence::default();
            for unit in text.split('|') {
                sequence.ids.extend(ids(unit));
                sequence
                    .continues
                    .extend((0..unit.len()).map(|index| index > 0));
            }
            sequence
        });
        merge_sequences(&base, &left, &right)
    }

    fn merge_sequences(
        base: &Sequence,
        left: &Sequence,
        right: &Sequence,
    ) -> Result<String, AbstainReason> {
        let merged = merge_ids(base, left, right);
        let swapped = merge_ids(base, right, left);
        assert_eq!(merged, swapped, "the sides are interchangeable");
        merged.map(|tokens| {
            tokens
                .into_iter()
                .filter_map(char::from_u32)
                .collect::<String>()
        })
    }

    fn rebuild(base: &[u32], side: &[u32], hunks: &[Hunk]) -> Vec<u32> {
        let mut output = Vec::new();
        let mut cursor = 0;
        for hunk in hunks {
            output.extend_from_slice(&base[cursor..hunk.base.start]);
            output.extend_from_slice(&side[hunk.side.clone()]);
            cursor = hunk.base.end;
        }
        output.extend_from_slice(&base[cursor..]);
        output
    }

    /// Length of a longest common subsequence, by the plain quadratic table.
    fn common_length(a: &[u32], b: &[u32]) -> usize {
        let mut row = vec![0; b.len() + 1];
        for x in a {
            let mut diagonal = 0;
            for (index, y) in b.iter().enumerate() {
                let above = row[index + 1];
                row[index + 1] = if x == y {
                    diagonal + 1
                } else {
                    above.max(row[index])
                };
                diagonal = above;
            }
        }
        row[b.len()]
    }

    #[test]
    fn diff_rebuilds_the_side_with_the_fewest_edits() {
        // Every pair of sequences up to five tokens over two letters.
        let sequences: Vec<Vec<u32>> = (0..=5_u32)
            .flat_map(|length| {
                (0..1_u32 << length)
                    .map(move |bits| (0..length).map(|index| (bits >> index) & 1).collect())
            })
            .collect();
        for base in &sequences {
            for side in &sequences {
                let hunks = diff(base, side).unwrap();
                assert_eq!(&rebuild(base, side, &hunks), side);
                let edits: usize = hunks
                    .iter()
                    .map(|hunk| hunk.base.len() + hunk.side.len())
                    .sum();
                let shortest = base.len() + side.len() - 2 * common_length(base, side);
                assert_eq!(edits, shortest, "{base:?} to {side:?}");
                assert!(
                    hunks
                        .windows(2)
                        .all(|pair| pair[0].base.end < pair[1].base.start)
                );
            }
        }
    }

    #[test]
    fn merges_changes_separated_by_a_stable_token() {
        assert_eq!(merge("abcde", "xbcde", "abcdy").unwrap(), "xbcdy");
        assert_eq!(merge("abc", "xbc", "aby").unwrap(), "xby");
        assert_eq!(merge("abcde", "acde", "abcdef").unwrap(), "acdef");
        assert_eq!(merge("abcdef", "1bc3ef", "ab2de4").ok(), None);
        assert_eq!(
            merge("abcdefgh", "1bcd3fgh", "ab2defg4").unwrap(),
            "1b2d3fg4"
        );
    }

    #[test]
    fn touching_and_overlapping_changes_abstain() {
        for (base, left, right) in [
            ("ab", "xb", "ay"),
            ("abc", "axc", "ayc"),
            ("abc", "axbc", "aybc"),
            ("abc", "ac", "axbc"),
            ("abcd", "ad", "abxd"),
            ("", "x", "y"),
        ] {
            assert_eq!(merge(base, left, right), Err(AbstainReason::Overlap));
        }
    }

    #[test]
    fn a_change_covers_its_whole_unit_in_the_base_and_in_the_side() {
        // One unit of the base.
        assert_eq!(
            merge_units("abc", "xbc", "aby"),
            Err(AbstainReason::Overlap)
        );
        // A unit only one side formed.
        assert_eq!(
            merge_units("a|b|c|d", "axb|c|d", "y|b|c|d"),
            Err(AbstainReason::Overlap)
        );
        assert_eq!(
            merge_units("a|b|c|d", "a|bxc|d", "a|b|y|d"),
            Err(AbstainReason::Overlap)
        );
        // Two changes of one side inside one unit.
        assert_eq!(
            merge_units("abcde|f", "xbcdy|f", "abzde|f"),
            Err(AbstainReason::Overlap)
        );
        // Whole units between the changes keep them apart.
        assert_eq!(
            merge_units("ab|c|de", "xb|c|de", "ab|c|dy").unwrap(),
            "xbcdy"
        );
        assert_eq!(
            merge_units("ab|c|de", "xb|c|de", "xb|c|dy").unwrap(),
            "xbcdy"
        );
    }

    #[test]
    fn units_split_the_tokens_without_losing_any() {
        let sequence = Sequence {
            ids: ids("abcd"),
            continues: vec![false, true, false, true],
        };
        let units: Vec<_> = sequence.units().collect();
        assert_eq!(units, [ids("ab"), ids("cd")]);
        let plain = Sequence {
            ids: ids("ab"),
            continues: Vec::new(),
        };
        assert_eq!(plain.units().count(), 2);
        assert_eq!(Sequence::default().units().count(), 0);
    }

    #[test]
    fn identical_changes_apply_once() {
        assert_eq!(merge("abcde", "axcde", "axcdy").unwrap(), "axcdy");
        assert_eq!(merge("abcde", "acde", "acdy").unwrap(), "acdy");
        assert_eq!(merge("abcde", "axbcde", "axbcdy").unwrap(), "axbcdy");
    }

    #[test]
    fn a_change_with_several_positions_touches_all_of_them() {
        // Inserting one more `a` has no unique position, so a change next to the run overlaps it.
        assert_eq!(
            merge("baaac", "baaaac", "xaaac"),
            Err(AbstainReason::Overlap)
        );
        assert_eq!(
            merge("baaac", "baaaac", "baaax"),
            Err(AbstainReason::Overlap)
        );
        assert_eq!(merge("baaac", "baac", "xaaac"), Err(AbstainReason::Overlap));
        // The same insertion from both sides is one change, wherever each diff put it.
        assert_eq!(merge("baaacd", "baaaacd", "baaaacx").unwrap(), "baaaacx");
    }

    #[test]
    fn the_caps_abstain() {
        let many = u32::try_from(MAX_MIDDLE_TOKENS).unwrap();
        let base: Vec<u32> = (0..=many + 1).collect();
        let mut ends = base.clone();
        ends[0] = u32::MAX;
        *ends.last_mut().unwrap() = u32::MAX;
        assert_eq!(diff(&base, &ends), Err(AbstainReason::TooManyTokens));

        let edits = u32::try_from(MAX_EDIT_DISTANCE / 2).unwrap();
        let base: Vec<u32> = (0..edits).collect();
        let replaced: Vec<u32> = (edits..2 * edits).collect();
        assert_eq!(diff(&base, &replaced).unwrap().len(), 1);
        let base: Vec<u32> = (0..=edits).collect();
        let replaced: Vec<u32> = (edits + 1..=2 * edits + 1).collect();
        assert_eq!(diff(&base, &replaced), Err(AbstainReason::TooManyEdits));
    }

    #[test]
    fn one_contiguous_insertion_or_deletion_needs_no_search() {
        let long: Vec<u32> = (0..u32::try_from(MAX_MIDDLE_TOKENS * 2).unwrap()).collect();
        assert_eq!(diff(&[], &long).unwrap().len(), 1);
        assert_eq!(diff(&long, &long[..1]).unwrap().len(), 1);
    }
}
