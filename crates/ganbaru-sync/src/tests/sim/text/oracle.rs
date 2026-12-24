//! Every operation of a run, whatever each device kept, and the base the two contexts of a pair
//! leave among them. It shares no code with the derivation it checks.

use std::collections::{BTreeMap, BTreeSet};

use ganbaru_sync_contracts::{
    Content, Digest32, Envelope, Field, GroupId, Seq, SpaceId, TableId, WriterId,
};

use super::SetId;
use crate::tests::replica::Replica;

type Vector = BTreeMap<WriterId, Seq>;

struct Archived {
    space: SpaceId,
    writer: WriterId,
    seq: Seq,
    previous: Digest32,
    /// What it saw, without itself.
    seen: Vector,
    /// The text it writes of each row.
    texts: BTreeMap<String, String>,
}

/// The operations of a run. A writer's operation is told from another one it signed with the
/// same sequence by its digest.
pub(super) struct Archive {
    table: TableId,
    group: GroupId,
    ops: BTreeMap<Digest32, Archived>,
}

fn covers(vector: &Vector, writer: &WriterId, seq: Seq) -> bool {
    vector.get(writer).is_some_and(|seen| *seen >= seq)
}

impl Archive {
    pub(super) fn new(table: TableId, group: GroupId) -> Self {
        Self {
            table,
            group,
            ops: BTreeMap::new(),
        }
    }

    /// Adds the operations of `envelopes`, whose chains start at the genesis or at operations
    /// added before.
    pub(super) fn add(&mut self, mut envelopes: Vec<Vec<u8>>) {
        envelopes.sort_by_key(|bytes| Envelope::decode(bytes).unwrap().seq);
        for bytes in &envelopes {
            let envelope = Envelope::decode(bytes).unwrap();
            let digest = envelope.hash();
            if self.ops.contains_key(&digest) {
                continue;
            }
            let operation = envelope.operation().unwrap();
            let mut seen = Vector::new();
            if operation.seq > 1 {
                let before = self
                    .ops
                    .get(&operation.previous_hash)
                    .expect("the archive holds whole chains");
                seen.clone_from(&before.seen);
                seen.insert(before.writer, before.seq);
            }
            for (writer, seq) in &operation.header.dependencies {
                let known = seen.entry(*writer).or_default();
                *known = (*known).max(*seq);
            }
            let mut texts = BTreeMap::new();
            if let Content::Changes(changes) = &operation.content {
                for change in changes.iter().filter(|change| change.table == self.table) {
                    for group in &change.groups {
                        if group.group != self.group {
                            continue;
                        }
                        if let [Field::Text(text)] = group.value.fields() {
                            texts.insert(change.row.as_str().to_owned(), text.clone());
                        }
                    }
                }
            }
            self.ops.insert(
                digest,
                Archived {
                    space: operation.space,
                    writer: operation.writer,
                    seq: operation.seq,
                    previous: operation.previous_hash,
                    seen,
                    texts,
                },
            );
        }
    }

    /// Adds what `replica` stores with a body, of every space. Called before anything takes a
    /// body or an operation away from it.
    pub(super) async fn harvest(&mut self, replica: &mut Replica) {
        let envelopes: Vec<Vec<u8>> =
            sqlx::query_scalar("SELECT envelope FROM sync_ops WHERE length(envelope) > 0")
                .fetch_all(&mut replica.conn)
                .await
                .unwrap();
        self.add(envelopes);
    }

    /// Positions of the chain that ends with `last`, by sequence.
    fn chain(&self, last: &Archived) -> BTreeMap<Seq, &Archived> {
        let mut chain = BTreeMap::new();
        let mut previous = last.previous;
        for seq in (1..last.seq).rev() {
            let op = &self.ops[&previous];
            chain.insert(seq, op);
            previous = op.previous;
        }
        chain
    }

    /// Asserts that `base` is the newest write of the row that both versions of `set` saw, by a
    /// writer of either, with the text it signed, and that it saw every operation of any other
    /// writer that both saw.
    pub(super) fn check(&self, set: &SetId, base: &(WriterId, Seq, String)) {
        let (row, versions) = set;
        let [one, two] = versions.as_slice() else {
            panic!("a base of {} versions", versions.len());
        };
        let [first, second] = [one, two].map(|(writer, seq, context, text)| {
            let claimed: Vector = context.iter().copied().collect();
            self.ops
                .values()
                .find(|op| {
                    (op.writer, op.seq) == (*writer, *seq)
                        && op.texts.get(row) == Some(text)
                        && op.seen == claimed
                })
                .unwrap_or_else(|| panic!("no operation signed the version {one:?} of {row}"))
        });
        let shared: Vector = first
            .seen
            .iter()
            .filter_map(|(writer, seq)| {
                let other = second.seen.get(writer)?;
                Some((*writer, *seq.min(other)))
            })
            .collect();
        let chains: BTreeMap<WriterId, BTreeMap<Seq, &Archived>> = [first, second]
            .into_iter()
            .map(|op| (op.writer, self.chain(op)))
            .collect();
        let (writer, seq, text) = base;
        assert!(
            covers(&shared, writer, *seq),
            "a version of {set:?} did not see the base {base:?}"
        );
        let chain = chains
            .get(writer)
            .unwrap_or_else(|| panic!("the base {base:?} of {set:?} is a third writer's"));
        let signed = chain[seq];
        assert_eq!(
            signed.texts.get(row),
            Some(text),
            "the writer signed another base of {set:?}"
        );
        assert_eq!(
            [first.space, second.space],
            [signed.space; 2],
            "a base of another space"
        );
        let mut seen = signed.seen.clone();
        seen.insert(*writer, *seq);
        for op in self.ops.values().filter(|op| op.space == signed.space) {
            let on_another_branch = chains.get(&op.writer).is_some_and(|chain| {
                chain
                    .get(&op.seq)
                    .is_none_or(|known| !std::ptr::eq(*known, op))
            });
            if on_another_branch || !covers(&shared, &op.writer, op.seq) {
                continue;
            }
            let third = !chains.contains_key(&op.writer);
            assert!(
                !(third || op.texts.contains_key(row)) || covers(&seen, &op.writer, op.seq),
                "both versions of {set:?} saw operation {} of {}, which the base {base:?} did not",
                op.seq,
                op.writer
            );
        }
    }

    /// How many operations write `row` with one of `texts`, and how many write another one.
    pub(super) fn writes(&self, row: &str, texts: &BTreeSet<&str>) -> (usize, usize) {
        let written = self.ops.values().filter_map(|op| op.texts.get(row));
        let (settled, edited): (Vec<_>, Vec<_>) =
            written.partition(|text| texts.contains(text.as_str()));
        (settled.len(), edited.len())
    }

    /// Whether `writer` signed two operations with one sequence, both after it saw an operation
    /// that writes one of `texts`.
    pub(super) fn forks_above(&self, writer: WriterId, texts: &BTreeSet<&str>) -> bool {
        let settles: Vec<&Archived> = self
            .ops
            .values()
            .filter(|op| op.writer != writer)
            .filter(|op| op.texts.values().any(|text| texts.contains(text.as_str())))
            .collect();
        let mut signed: BTreeMap<(Seq, Digest32), Vec<&Archived>> = BTreeMap::new();
        for op in self.ops.values().filter(|op| op.writer == writer) {
            signed.entry((op.seq, op.previous)).or_default().push(op);
        }
        signed.values().any(|branches| {
            settles.iter().any(|settle| {
                branches
                    .iter()
                    .filter(|op| covers(&op.seen, &settle.writer, settle.seq))
                    .count()
                    > 1
            })
        })
    }
}
