use std::sync::Arc;
use std::time::{Duration, Instant};

use yrs::types::Attrs;
use yrs::{Any, Doc, Number, ReadTxn, StateVector, Text, TextRef, Transact};

use super::{
    MergeError, Merged, Stored, TEXT_ROOT, TextError, TextLimits, check_pending, check_state,
    check_update, merge,
};

const LIMITS: TextLimits = TextLimits::STANDARD;

/// Upper bound for the worst merges the standard limits admit. Measured worst cases on the
/// development mini PC take about 2 s, leaving room for a loaded test machine; the bound
/// catches work escaping the budgets, which takes minutes at these sizes.
const WORST_MERGE: Duration = Duration::from_secs(20);

/// A writer with a fixed client id over its own document.
struct Writer {
    doc: Doc,
    text: TextRef,
}

impl Writer {
    fn new(client: u64) -> Self {
        let doc = Doc::with_client_id(client);
        let text = doc.get_or_insert_text(TEXT_ROOT);
        Self { doc, text }
    }

    /// Starts from a merged document, as a device loading a stored document would.
    fn from_merged(client: u64, merged: &Merged) -> Self {
        let writer = Self::new(client);
        for part in [&merged.state, &merged.pending] {
            if !part.is_empty() {
                let update = super::decode(part).expect("stored part decodes");
                writer
                    .doc
                    .transact_mut()
                    .apply_update(update)
                    .expect("stored part applies");
            }
        }
        writer
    }

    /// Runs one local edit and returns its update.
    fn edit(&self, change: impl FnOnce(&TextRef, &mut yrs::TransactionMut)) -> Vec<u8> {
        let mut txn = self.doc.transact_mut();
        change(&self.text, &mut txn);
        txn.encode_update_v1()
    }

    fn insert(&self, index: u32, chunk: &str) -> Vec<u8> {
        self.edit(|text, txn| text.insert(txn, index, chunk))
    }
}

/// Merges updates into a new document.
fn fresh(updates: &[&[u8]]) -> Result<Merged, MergeError> {
    merge(Stored::default(), updates, &LIMITS)
}

/// The refusal of the one update in a merge, which must be an operation fault.
fn operation_fault(result: Result<Merged, MergeError>) -> TextError {
    match result {
        Err(MergeError::Operation { index: 0, error }) => error,
        other => panic!("expected an operation fault, got {other:?}"),
    }
}

/// Appends an unsigned LEB128 varint.
fn var(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// Appends a length-prefixed string.
fn string(out: &mut Vec<u8>, value: &str) {
    var(out, value.len() as u64);
    out.extend_from_slice(value.as_bytes());
}

/// An update with one client, one root item of `info` kind with `content`, and no deletes.
fn root_item(client: u64, clock: u64, info: u8, content: &[&str]) -> Vec<u8> {
    let mut out = vec![1, 1];
    var(&mut out, client);
    var(&mut out, clock);
    out.push(info);
    out.push(1);
    string(&mut out, TEXT_ROOT);
    for part in content {
        string(&mut out, part);
    }
    out.push(0);
    out
}

/// An update with one client, one root string item, and an empty delete set.
fn root_string(client: u64, clock: u64, chunk: &str) -> Vec<u8> {
    root_item(client, clock, 4, &[chunk])
}

/// An update with no structs and one client's delete ranges.
fn deletes(client: u64, ranges: &[(u64, u64)]) -> Vec<u8> {
    let mut out = vec![0, 1];
    var(&mut out, client);
    var(&mut out, ranges.len() as u64);
    for (clock, len) in ranges {
        var(&mut out, *clock);
        var(&mut out, *len);
    }
    out
}

/// An update of `count` one-character root items without origins from one client.
fn originless_items(client: u64, clock: u64, count: u64) -> Vec<u8> {
    let mut out = vec![1];
    var(&mut out, count);
    var(&mut out, client);
    var(&mut out, clock);
    for _ in 0..count {
        out.push(4);
        out.push(1);
        string(&mut out, TEXT_ROOT);
        string(&mut out, "a");
    }
    out.push(0);
    out
}

/// A deterministic xorshift generator for garbage inputs.
struct Xorshift(u64);

impl Xorshift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}

fn assert_no_panic(bytes: &[u8]) {
    let result = fresh(&[bytes]);
    assert!(
        !matches!(result, Err(MergeError::Budget(TextError::Panicked))),
        "merge panicked on {bytes:?}"
    );
    if let Ok(merged) = result {
        check_state(&merged.state, &LIMITS).expect("merged state passes the scan");
        if merged.has_pending() {
            check_pending(&merged.pending, &LIMITS).expect("pending part passes the scan");
        }
    }
}

fn sample_updates() -> Vec<Vec<u8>> {
    let writer = Writer::new(7);
    let bold = Attrs::from([(Arc::from("bold"), Any::Bool(true))]);
    vec![
        writer.insert(0, "hello brave world"),
        writer.edit(|text, txn| text.remove_range(txn, 6, 6)),
        writer.edit(|text, txn| text.format(txn, 0, 5, bold)),
        writer.edit(|text, txn| {
            text.insert_embed(txn, 5, Any::String(Arc::from("image")));
        }),
    ]
}

#[test]
fn text_merge_renders_strings_formats_embeds_and_deletions() {
    let updates = sample_updates();
    let refs: Vec<&[u8]> = updates.iter().map(Vec::as_slice).collect();
    for update in &refs {
        check_update(update, &LIMITS).expect("local update passes the scan");
    }
    let merged = fresh(&refs).expect("merge");
    assert_eq!(merged.plain, "hello world");
    assert!(!merged.has_pending());
    check_state(&merged.state, &LIMITS).expect("state passes the scan");

    let reloaded = merge(merged.stored(), &[], &LIMITS).expect("reload");
    assert_eq!(reloaded.plain, "hello world");
    assert_eq!(reloaded.state, merged.state);
}

#[test]
fn text_merge_of_empty_inputs_is_an_empty_document() {
    let merged = fresh(&[]).expect("merge");
    assert_eq!(merged.plain, "");
    assert!(!merged.has_pending());
    check_state(&merged.state, &LIMITS).expect("empty state passes the scan");
}

#[test]
fn text_merge_converges_in_any_delivery_order_and_is_idempotent() {
    let base = fresh(&[&Writer::new(1).insert(0, "shared")]).expect("base");
    let left = Writer::from_merged(2, &base).insert(0, "left ");
    let right = Writer::from_merged(3, &base).insert(6, " right");

    let one = merge(base.stored(), &[&left, &right], &LIMITS).expect("merge");
    let two = merge(base.stored(), &[&right, &left], &LIMITS).expect("merge");
    assert_eq!(one.plain, "left shared right");
    assert_eq!(one.plain, two.plain);
    assert_eq!(one.state, two.state);

    let again = merge(one.stored(), &[&left, &right, &left], &LIMITS).expect("merge");
    assert_eq!(again.plain, one.plain);
    assert_eq!(again.state, one.state);
}

#[test]
fn text_merge_keeps_pending_structs_apart_until_their_dependency_arrives() {
    let writer = Writer::new(5);
    let first = writer.insert(0, "a");
    let second = writer.insert(1, "b");

    let waiting = fresh(&[&second]).expect("merge");
    assert!(waiting.has_pending());
    assert_eq!(waiting.plain, "");
    check_state(&waiting.state, &LIMITS).expect("state passes the scan");
    let shape = check_pending(&waiting.pending, &LIMITS).expect("pending part passes the scan");
    assert_eq!(shape.structs, 1);

    let complete = merge(waiting.stored(), &[&first], &LIMITS).expect("merge");
    assert!(!complete.has_pending());
    assert_eq!(complete.plain, "ab");
}

#[test]
fn text_scan_rejects_every_truncated_prefix() {
    for update in sample_updates() {
        for end in 0..update.len() {
            let error = operation_fault(fresh(&[&update[..end]]));
            assert!(
                matches!(error, TextError::Malformed(_)),
                "prefix of {end} bytes gave {error:?}"
            );
        }
    }
}

#[test]
fn text_scan_rejects_trailing_bytes() {
    let mut update = Writer::new(1).insert(0, "x");
    update.push(0);
    assert_eq!(
        check_update(&update, &LIMITS),
        Err(TextError::TrailingBytes)
    );
    assert_eq!(operation_fault(fresh(&[&update])), TextError::TrailingBytes);
}

#[test]
fn text_scan_rejects_oversized_inputs_before_parsing() {
    let update = vec![0; LIMITS.max_update_bytes + 1];
    assert!(matches!(
        operation_fault(fresh(&[&update])),
        TextError::Oversized { what: "update", .. }
    ));
    let state = vec![0; LIMITS.max_state_bytes + 1];
    let stored = Stored {
        state: &state,
        pending: &[],
    };
    assert!(matches!(
        merge(stored, &[], &LIMITS),
        Err(MergeError::Stored(TextError::Oversized {
            what: "state",
            ..
        }))
    ));
    let pending = vec![0; LIMITS.max_pending_bytes + 1];
    let stored = Stored {
        state: &[],
        pending: &pending,
    };
    assert!(matches!(
        merge(stored, &[], &LIMITS),
        Err(MergeError::Stored(TextError::Oversized {
            what: "pending part",
            ..
        }))
    ));
}

#[test]
fn text_merge_reports_batch_limits_as_budget_faults() {
    let update = Writer::new(1).insert(0, "x");
    let many = vec![update.as_slice(); LIMITS.max_updates + 1];
    assert!(matches!(
        fresh(&many),
        Err(MergeError::Budget(TextError::TooMany {
            what: "updates in one merge",
            ..
        }))
    ));

    let tight = TextLimits {
        max_merge_bytes: update.len() * 2 - 1,
        ..LIMITS
    };
    assert!(matches!(
        merge(Stored::default(), &[&update, &update], &tight),
        Err(MergeError::Budget(TextError::Oversized {
            what: "merge input",
            ..
        }))
    ));

    let tight = TextLimits {
        max_merge_refs: 1,
        ..LIMITS
    };
    assert!(matches!(
        merge(Stored::default(), &[&update, &update], &tight),
        Err(MergeError::Budget(TextError::TooMany {
            what: "structs and delete ranges in one merge",
            ..
        }))
    ));

    let base = fresh(&[&update]).expect("base");
    let tight = TextLimits {
        max_merge_scan_steps: 1,
        ..LIMITS
    };
    merge(Stored::default(), &[&update], &tight).expect("one reference into nothing");
    assert!(matches!(
        merge(base.stored(), &[&update], &tight),
        Err(MergeError::Budget(TextError::TooMany {
            what: "conflict scan steps in one merge",
            ..
        }))
    ));
}

#[test]
fn text_merge_reports_a_merged_state_above_its_bound_as_a_budget_fault() {
    let first = Writer::new(1).insert(0, "first writer text");
    let second = Writer::new(2).insert(0, "second writer text");
    let tight = TextLimits {
        max_state_bytes: first.len().max(second.len()),
        ..LIMITS
    };
    merge(Stored::default(), &[&first], &tight).expect("one writer fits");
    assert!(matches!(
        merge(Stored::default(), &[&first, &second], &tight),
        Err(MergeError::Budget(TextError::Oversized {
            what: "state",
            ..
        }))
    ));
}

#[test]
fn text_merge_classifies_a_budget_overrun_the_same_in_both_delivery_orders() {
    let chars = 100_000;
    let insert = Writer::new(1).insert(0, &"a".repeat(chars));
    let ranges: Vec<(u64, u64)> = (0..chars as u64 / 2).map(|i| (2 * i + 1, 1)).collect();
    let removals: Vec<Vec<u8>> = ranges
        .chunks(LIMITS.max_update_delete_ranges)
        .map(|chunk| deletes(1, chunk))
        .collect();
    let mut operations = vec![insert.clone()];
    operations.extend(removals.iter().cloned());
    for operation in &operations {
        check_update(operation, &LIMITS).expect("every operation is valid on its own");
    }

    // A replica merges each operation as it arrives and keeps its document when one is refused.
    let deliver = |order: &[Vec<u8>]| {
        let mut current = fresh(&[]).expect("empty document");
        let mut budget_faults = 0;
        for operation in order {
            match merge(current.stored(), &[operation], &LIMITS) {
                Ok(merged) => current = merged,
                Err(MergeError::Budget(_)) => budget_faults += 1,
                Err(other) => panic!("operation refused as {other:?}"),
            }
        }
        budget_faults
    };
    let mut reversed = removals.clone();
    reversed.push(insert.clone());
    assert!(
        deliver(&operations) > 0,
        "inserting first overruns the state or a work budget"
    );
    assert!(
        deliver(&reversed) > 0,
        "deleting first overruns the pending part or a work budget"
    );

    let forward: Vec<&[u8]> = operations.iter().map(Vec::as_slice).collect();
    let backward: Vec<&[u8]> = forward.iter().rev().copied().collect();
    for batch in [forward, backward] {
        let result = fresh(&batch);
        assert!(matches!(result, Err(MergeError::Budget(_))), "{result:?}");
        assert_eq!(result.unwrap_err().invalid_update(), None);
    }
}

#[test]
fn text_scan_rejects_huge_declared_counts_without_reserving() {
    let mut clients = Vec::new();
    var(&mut clients, u64::from(u32::MAX));
    assert!(matches!(
        check_update(&clients, &LIMITS),
        Err(TextError::TooMany {
            what: "clients",
            ..
        })
    ));

    let mut structs = vec![1];
    var(&mut structs, u64::from(u32::MAX));
    assert!(matches!(
        check_update(&structs, &LIMITS),
        Err(TextError::TooMany {
            what: "structs",
            ..
        })
    ));

    let mut ranges = vec![0, 1, 1];
    var(&mut ranges, u64::from(u32::MAX));
    assert!(matches!(
        check_update(&ranges, &LIMITS),
        Err(TextError::TooMany {
            what: "delete ranges",
            ..
        })
    ));
}

#[test]
fn text_scan_bounds_pending_structs_and_deletions_together() {
    let half = LIMITS.max_pending_refs / 2 + 1;
    let mut bytes = originless_items(1, 0, half as u64);
    bytes.pop();
    bytes.extend_from_slice(&[1, 2]);
    var(&mut bytes, half as u64);
    for i in 0..half as u64 {
        var(&mut bytes, 2 * i);
        var(&mut bytes, 1);
    }
    assert!(matches!(
        check_pending(&bytes, &LIMITS),
        Err(TextError::TooMany {
            what: "structs and delete ranges",
            ..
        })
    ));
}

#[test]
fn text_scan_rejects_clock_and_delete_range_overflow() {
    let mut blocks = vec![1, 2, 1];
    var(&mut blocks, u64::from(u32::MAX - 1));
    blocks.extend_from_slice(&[0, 1, 0, 5, 0]);
    assert_eq!(
        check_update(&blocks, &LIMITS),
        Err(TextError::Malformed("clock overflow"))
    );

    let mut ranges = vec![0, 1, 1, 1];
    var(&mut ranges, u64::from(u32::MAX));
    ranges.push(2);
    assert_eq!(
        check_update(&ranges, &LIMITS),
        Err(TextError::Malformed("delete range overflow"))
    );
}

#[test]
fn text_scan_rejects_malformed_structure() {
    let cases: Vec<(Vec<u8>, TextError)> = vec![
        (
            root_string(1 << 53, 0, "a"),
            TextError::Malformed("client id above 53 bits"),
        ),
        (vec![0x80, 0x00, 0], TextError::Malformed("overlong varint")),
        (
            vec![0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02],
            TextError::Malformed("varint above 64 bits"),
        ),
        (vec![0, 0, 0], TextError::TrailingBytes),
        (
            vec![2, 1, 1, 0, 0, 1, 1, 1, 0, 0, 1, 0],
            TextError::Malformed("client listed twice"),
        ),
        (
            vec![0, 2, 1, 1, 0, 1, 1, 1, 0, 1],
            TextError::Malformed("delete client listed twice"),
        ),
        (
            vec![1, 1, 1, 0, 0, 0, 0],
            TextError::Malformed("empty range"),
        ),
        (
            vec![0, 1, 1, 1, 0, 0],
            TextError::Malformed("empty delete range"),
        ),
        (root_string(1, 0, ""), TextError::Malformed("empty string")),
        (
            vec![1, 1, 1, 0, 0x14, 1],
            TextError::Malformed("reserved info bit"),
        ),
        (
            vec![1, 1, 1, 0, 0xa4, 1, 0, 1],
            TextError::Malformed("parent key on an item with origins"),
        ),
    ];
    for (bytes, expected) in cases {
        assert_eq!(check_update(&bytes, &LIMITS), Err(expected), "{bytes:?}");
        assert_no_panic(&bytes);
    }
}

#[test]
fn text_scan_rejects_content_a_text_document_never_holds() {
    let mut other_root = vec![1, 1, 1, 0, 4, 1];
    string(&mut other_root, "other");
    string(&mut other_root, "a");
    other_root.push(0);
    assert_eq!(
        check_update(&other_root, &LIMITS),
        Err(TextError::Unsupported("root other than the text root"))
    );

    let mut nested = vec![1, 1, 1, 0, 4, 0, 2, 0];
    string(&mut nested, "a");
    nested.push(0);
    assert_eq!(
        check_update(&nested, &LIMITS),
        Err(TextError::Unsupported("nested parent"))
    );

    let mut map_entry = vec![1, 1, 1, 0, 0x24, 1];
    string(&mut map_entry, TEXT_ROOT);
    string(&mut map_entry, "key");
    string(&mut map_entry, "a");
    map_entry.push(0);
    assert_eq!(
        check_update(&map_entry, &LIMITS),
        Err(TextError::Unsupported("map entry"))
    );

    for (kind, reason) in [
        (2, "JSON array content"),
        (3, "binary content"),
        (7, "nested type"),
        (8, "array content"),
        (9, "subdocument"),
    ] {
        let mut bytes = vec![1, 1, 1, 0, kind, 1];
        string(&mut bytes, TEXT_ROOT);
        bytes.push(1);
        assert_eq!(
            check_update(&bytes, &LIMITS),
            Err(TextError::Unsupported(reason))
        );
    }
    for kind in [11, 12, 15] {
        let mut bytes = vec![1, 1, 1, 0, kind, 1];
        string(&mut bytes, TEXT_ROOT);
        bytes.push(1);
        assert_eq!(
            check_update(&bytes, &LIMITS),
            Err(TextError::Malformed("unknown content kind"))
        );
    }
}

#[test]
fn text_scan_rejects_deeply_nested_array_content_without_recursing() {
    let depth = 200_000;
    let mut bytes = vec![1, 1, 1, 0, 8, 1];
    string(&mut bytes, TEXT_ROOT);
    bytes.push(1);
    for _ in 0..depth {
        bytes.extend_from_slice(&[117, 1]);
    }
    bytes.push(127);
    bytes.push(0);
    let limits = TextLimits {
        max_update_bytes: bytes.len(),
        ..LIMITS
    };
    assert_eq!(
        check_update(&bytes, &limits),
        Err(TextError::Unsupported("array content"))
    );
}

#[test]
fn text_scan_bounds_embed_and_format_values() {
    let writer = Writer::new(1);
    let large = "x".repeat(LIMITS.max_value_bytes + 1);
    let embed = writer.edit(|text, txn| {
        text.insert_embed(txn, 0, Any::String(Arc::from(large.as_str())));
    });
    assert!(matches!(
        check_update(&embed, &LIMITS),
        Err(TextError::Oversized {
            what: "embed or format value",
            ..
        })
    ));

    let writer = Writer::new(2);
    writer.insert(0, "abc");
    let attrs = Attrs::from([(Arc::from(large.as_str()), Any::Bool(true))]);
    let format = writer.edit(|text, txn| text.format(txn, 0, 1, attrs));
    assert!(matches!(
        check_update(&format, &LIMITS),
        Err(TextError::Oversized {
            what: "embed or format value",
            ..
        })
    ));
}

#[test]
fn text_scan_admits_only_canonical_json_scalars_as_values() {
    let writer = Writer::new(3);
    writer.insert(0, "abc");
    let scalars = [
        Any::String(Arc::from("image-1")),
        Any::Number(Number::Float(1.5)),
        Any::Number(Number::Int(42)),
        Any::Number(Number::Float(1e15)),
        Any::Bool(false),
        Any::Null,
    ];
    for value in scalars {
        let embed = writer.edit(|text, txn| {
            text.insert_embed(txn, 0, value.clone());
        });
        check_update(&embed, &LIMITS).expect("scalar embed passes the scan");
        let attrs = Attrs::from([(Arc::from("mark"), value)]);
        let format = writer.edit(|text, txn| text.format(txn, 0, 1, attrs));
        check_update(&format, &LIMITS).expect("scalar format passes the scan");
    }

    for source in ["{\"id\":\"a\",\"kind\":\"mention\"}", " {}", "[1]", "[]"] {
        assert_eq!(
            check_update(&root_item(4, 0, 5, &[source]), &LIMITS),
            Err(TextError::Unsupported("JSON object or array value")),
            "{source}"
        );
    }
    for source in ["1e15", "\"\\u0061\"", " true", "1.50", "01"] {
        let error = check_update(&root_item(4, 0, 5, &[source]), &LIMITS).unwrap_err();
        assert!(
            matches!(error, TextError::Malformed(_)),
            "{source} gave {error:?}"
        );
    }
    let nested = "[".repeat(LIMITS.max_value_bytes);
    assert_eq!(
        check_update(&root_item(4, 0, 6, &["mark", &nested]), &LIMITS),
        Err(TextError::Unsupported("JSON object or array value"))
    );
}

#[test]
fn text_merge_contains_a_panic_by_unwinding() {
    let caught = std::panic::catch_unwind(|| panic!("contained"));
    assert!(caught.is_err());
}

#[test]
fn text_merge_never_panics_on_garbage() {
    let mut rng = Xorshift(0x9e37_79b9_7f4a_7c15);
    for round in 0..20_000 {
        let len = (rng.next() % 64) as usize;
        let mut bytes = rng.bytes(len);
        if round % 2 == 0 && !bytes.is_empty() {
            bytes[0] %= 4;
        }
        assert_no_panic(&bytes);
    }
}

#[test]
fn text_merge_never_panics_on_mutated_updates() {
    let mut rng = Xorshift(0x2545_f491_4f6c_dd1d);
    let updates = sample_updates();
    for update in &updates {
        for index in 0..update.len() {
            for bit in 0..8 {
                let mut bytes = update.clone();
                bytes[index] ^= 1 << bit;
                assert_no_panic(&bytes);
            }
        }
        for _ in 0..2_000 {
            let mut bytes = update.clone();
            for _ in 0..1 + rng.next() % 4 {
                let index = (rng.next() as usize) % bytes.len();
                bytes[index] = rng.next() as u8;
            }
            assert_no_panic(&bytes);
        }
    }
}

/// An update with one client and one string item whose left origin is `origin`.
fn string_after(client: u64, clock: u64, origin: (u64, u64), chunk: &str) -> Vec<u8> {
    let mut out = vec![1, 1];
    var(&mut out, client);
    var(&mut out, clock);
    out.push(0x84);
    var(&mut out, origin.0);
    var(&mut out, origin.1);
    string(&mut out, chunk);
    out.push(0);
    out
}

#[test]
fn text_merge_parks_origin_cycles_as_pending() {
    let own = string_after(1, 0, (1, 0), "a");
    let forward = string_after(1, 0, (1, 5), "a");
    let left = string_after(1, 0, (2, 0), "a");
    let right = string_after(2, 0, (1, 0), "b");
    for updates in [vec![&own], vec![&forward], vec![&left, &right]] {
        let refs: Vec<&[u8]> = updates.iter().map(|update| update.as_slice()).collect();
        let merged = fresh(&refs).expect("merge returns");
        assert!(merged.has_pending());
        assert_eq!(merged.plain, "");
        check_state(&merged.state, &LIMITS).expect("state passes the scan");
        check_pending(&merged.pending, &LIMITS).expect("pending part passes the scan");
    }
}

#[test]
fn text_merge_accepts_unsorted_overlapping_and_distant_delete_ranges() {
    let base = fresh(&[&Writer::new(1).insert(0, "hello world")]).expect("base");
    let ranges = deletes(1, &[(6, 5), (0, 2), (6, 5), (1_000_000, 7)]);
    check_update(&ranges, &LIMITS).expect("delete set passes the scan");
    let merged = merge(base.stored(), &[&ranges], &LIMITS).expect("merge");
    assert_eq!(merged.plain, "llo ");
    assert!(
        merged.has_pending(),
        "the distant range waits for its structs"
    );
    let shape = check_pending(&merged.pending, &LIMITS).expect("pending part passes the scan");
    assert_eq!((shape.structs, shape.delete_ranges), (0, 1));
}

#[test]
fn text_merge_accepts_an_author_sharing_the_scratch_client_id() {
    let zero = Writer::new(super::SCRATCH_CLIENT).insert(0, "zero");
    let one = Writer::new(1).insert(0, "one");
    let merged = fresh(&[&zero, &one]).expect("merge");
    assert_eq!(merged.plain.len(), "zeroone".len());
    assert!(merged.plain.contains("zero") && merged.plain.contains("one"));
    let again = merge(merged.stored(), &[&zero], &LIMITS).expect("merge");
    assert_eq!(again.state, merged.state);
}

#[test]
fn text_merge_agrees_on_utf16_lengths_for_non_ascii_text() {
    let writer = Writer::new(4);
    let first = writer.insert(0, "héllo 😀");
    let second = writer.edit(|text, txn| {
        let end = text.len(txn);
        text.insert(txn, end, " 世界 👩‍💻");
    });
    let merged = fresh(&[&second, &first]).expect("merge");
    assert!(!merged.has_pending());
    assert_eq!(merged.plain, "héllo 😀 世界 👩‍💻");
    let reloaded = merge(merged.stored(), &[&first, &second], &LIMITS).expect("reload");
    assert_eq!(reloaded.state, merged.state);
}

/// Runs a merge and asserts it finishes within [`WORST_MERGE`].
fn timed(label: &str, stored: Stored<'_>, updates: &[Vec<u8>]) -> Result<Merged, MergeError> {
    let refs: Vec<&[u8]> = updates.iter().map(Vec::as_slice).collect();
    let started = Instant::now();
    let result = merge(stored, &refs, &LIMITS);
    let elapsed = started.elapsed();
    eprintln!("{label} took {elapsed:?}");
    assert!(elapsed < WORST_MERGE, "{label} took {elapsed:?}");
    assert!(!matches!(
        result,
        Err(MergeError::Budget(TextError::Panicked))
    ));
    result
}

/// Whether the merge budgets admit `updates` against `stored`.
fn admits(stored: Stored<'_>, updates: &[Vec<u8>]) -> bool {
    let state_structs = if stored.state.is_empty() {
        0
    } else {
        check_state(stored.state, &LIMITS).expect("state").structs
    };
    let refs: usize = updates
        .iter()
        .map(|update| check_update(update, &LIMITS).expect("update").refs())
        .sum();
    let bytes =
        stored.state.len() + stored.pending.len() + updates.iter().map(Vec::len).sum::<usize>();
    super::check_budget(updates.len(), bytes, refs, state_structs, &LIMITS).is_ok()
}

/// The most references `build` can supply that the merge budgets still admit against
/// `stored`, with the updates for that many and for one more.
fn largest_admitted(
    stored: Stored<'_>,
    build: impl Fn(u64) -> Vec<Vec<u8>>,
) -> (u64, Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let (mut low, mut high) = (1, LIMITS.max_merge_refs as u64 + 1);
    assert!(admits(stored, &build(low)), "one reference is admitted");
    assert!(!admits(stored, &build(high)), "the reference bound holds");
    while high - low > 1 {
        let mid = (low + high) / 2;
        if admits(stored, &build(mid)) {
            low = mid;
        } else {
            high = mid;
        }
    }
    (low, build(low), build(high))
}

/// Whether a merge ran to completion: it succeeded or only its result was over a bound.
fn ran(result: &Result<Merged, MergeError>) -> bool {
    matches!(
        result,
        Ok(_)
            | Err(MergeError::Budget(
                TextError::Oversized {
                    what: "state" | "pending part",
                    ..
                } | TextError::TooMany {
                    what: "structs" | "delete ranges" | "structs and delete ranges",
                    ..
                }
            ))
    )
}

/// Whether a merge was refused by a work budget before it ran.
fn over_work_budget(result: &Result<Merged, MergeError>) -> bool {
    matches!(
        result,
        Err(MergeError::Budget(TextError::TooMany {
            what: "conflict scan steps in one merge" | "split walk bytes in one merge",
            ..
        }))
    )
}

/// One-character deletions at `clocks`, split into updates of the largest size.
fn deletions(clocks: impl Iterator<Item = u64>) -> Vec<Vec<u8>> {
    let ranges: Vec<(u64, u64)> = clocks.map(|clock| (clock, 1)).collect();
    ranges
        .chunks(LIMITS.max_update_delete_ranges)
        .map(|chunk| deletes(1, chunk))
        .collect()
}

#[test]
fn text_merge_worst_case_splits_of_the_longest_item_finish() {
    // One writer's text filling the state budget, which the state holds as one item.
    let writer = Writer::new(1);
    let chunk = "a".repeat(LIMITS.max_state_bytes / 2 - 1024);
    let first = writer.insert(0, &chunk);
    let second = writer.insert(chunk.len() as u32, &chunk);
    let base = fresh(&[&first, &second]).expect("long item fits the state");
    let len = 2 * chunk.len() as u64;

    type Layout = fn(u64, u64, u64) -> u64;
    let layouts: [(&str, Layout); 3] = [
        ("ascending", |i, _, _| 2 * i + 1),
        ("descending", |i, _, len| len - 2 - 2 * i),
        ("spread", |i, refs, len| i * (len / refs) + 1),
    ];
    for (label, at) in layouts {
        let (refs, updates, over) = largest_admitted(base.stored(), |refs| {
            deletions((0..refs).map(|i| at(i, refs, len)))
        });
        let result = timed(&format!("{refs} {label} splits"), base.stored(), &updates);
        assert!(ran(&result), "{result:?}");
        assert!(over_work_budget(&merge(
            base.stored(),
            &as_slices(&over),
            &LIMITS
        )));
    }
}

#[test]
fn text_merge_worst_case_concurrent_siblings_finish() {
    let per_update = LIMITS.max_update_structs as u64;
    let state_items = LIMITS.max_state_structs as u64 - per_update;
    // A full state of one client's originless items, which order without scanning one another,
    // built outside the merge budgets and then reloaded through them.
    let builder = Writer::new(9);
    for start in (0..state_items).step_by(per_update as usize) {
        let update = super::decode(&originless_items(1, start, per_update)).expect("decodes");
        builder
            .doc
            .transact_mut()
            .apply_update(update)
            .expect("applies");
    }
    let state = builder
        .doc
        .transact()
        .encode_state_as_update_v1(&StateVector::default());
    let stored = Stored {
        state: &state,
        pending: &[],
    };
    let current = timed("state re-integration", stored, &[]).expect("state reloads");

    // A higher client's originless items each scan past every item of the state.
    let (refs, updates, over) = largest_admitted(current.stored(), |refs| {
        (0..refs)
            .step_by(per_update as usize)
            .map(|start| originless_items(1 << 40, start, per_update.min(refs - start)))
            .collect()
    });
    let result = timed(&format!("{refs} siblings"), current.stored(), &updates);
    assert!(ran(&result), "{result:?}");
    assert!(over_work_budget(&merge(
        current.stored(),
        &as_slices(&over),
        &LIMITS
    )));
}

#[test]
fn text_merge_worst_case_state_reload_finishes() {
    // Clients in ascending order, each opening with an item after the last item of the client
    // before it and continuing with originless siblings. Reloading integrates the clients in
    // that order, and every originless item scans past the lower clients' items.
    const CLIENTS: u64 = 8;
    let per_client = LIMITS.max_state_structs as u64 / CLIENTS;
    let builder = Writer::new(9);
    let mut parts = Vec::new();
    for index in 0..CLIENTS {
        let client = (index + 1) << 40;
        let first = if index == 0 {
            0
        } else {
            parts.push(string_after(client, 0, (index << 40, per_client - 1), "b"));
            1
        };
        for start in (first..per_client).step_by(LIMITS.max_update_structs) {
            let count = (LIMITS.max_update_structs as u64).min(per_client - start);
            parts.push(originless_items(client, start, count));
        }
    }
    for part in &parts {
        let update = super::decode(part).expect("decodes");
        builder
            .doc
            .transact_mut()
            .apply_update(update)
            .expect("applies");
    }
    let state = builder
        .doc
        .transact()
        .encode_state_as_update_v1(&StateVector::default());
    let shape = check_state(&state, &LIMITS).expect("state passes the scan");
    eprintln!("hostile state holds {} structs", shape.structs);
    let stored = Stored {
        state: &state,
        pending: &[],
    };
    let current = timed("hostile state reload", stored, &[]).expect("state reloads");

    // The full state still admits an update of the most structs, each scanning past it all.
    let update = originless_items((CLIENTS + 1) << 40, 0, LIMITS.max_update_structs as u64);
    let result = timed(
        "full update over a hostile state",
        current.stored(),
        &[update],
    );
    assert!(ran(&result), "{result:?}");
}

fn as_slices(updates: &[Vec<u8>]) -> Vec<&[u8]> {
    updates.iter().map(Vec::as_slice).collect()
}
