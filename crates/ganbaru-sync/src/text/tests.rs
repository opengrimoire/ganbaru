use std::sync::Arc;

use yrs::types::Attrs;
use yrs::{Any, Doc, Text, TextRef, Transact};

use super::{TEXT_ROOT, TextError, TextLimits, check_state, check_update, merge};

const LIMITS: TextLimits = TextLimits::STANDARD;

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

    /// Starts from a merged state, as a device loading a stored document would.
    fn from_state(client: u64, state: &[u8]) -> Self {
        let writer = Self::new(client);
        let update = super::decode(state).expect("state decodes");
        writer
            .doc
            .transact_mut()
            .apply_update(update)
            .expect("state applies");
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

/// An update with one client, one root string item, and an empty delete set.
fn root_string(client: u64, clock: u64, chunk: &str) -> Vec<u8> {
    let mut out = vec![1, 1];
    var(&mut out, client);
    var(&mut out, clock);
    out.push(4);
    out.push(1);
    string(&mut out, TEXT_ROOT);
    string(&mut out, chunk);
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
    let result = merge(&[], &[bytes], &LIMITS);
    assert!(
        !matches!(result, Err(TextError::Panicked)),
        "merge panicked on {bytes:?}"
    );
    if let Ok(merged) = result {
        check_state(&merged.state, &LIMITS).expect("merged state passes the scan");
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
    let merged = merge(&[], &refs, &LIMITS).expect("merge");
    assert_eq!(merged.plain, "hello world");
    assert!(!merged.pending);
    check_state(&merged.state, &LIMITS).expect("state passes the scan");

    let reloaded = merge(&merged.state, &[], &LIMITS).expect("reload");
    assert_eq!(reloaded.plain, "hello world");
}

#[test]
fn text_merge_of_empty_inputs_is_an_empty_document() {
    let merged = merge(&[], &[], &LIMITS).expect("merge");
    assert_eq!(merged.plain, "");
    assert!(!merged.pending);
    check_state(&merged.state, &LIMITS).expect("empty state passes the scan");
}

#[test]
fn text_merge_converges_in_any_delivery_order_and_is_idempotent() {
    let base = merge(&[], &[&Writer::new(1).insert(0, "shared")], &LIMITS).expect("base");
    let left = Writer::from_state(2, &base.state).insert(0, "left ");
    let right = Writer::from_state(3, &base.state).insert(6, " right");

    let one = merge(&base.state, &[&left, &right], &LIMITS).expect("merge");
    let two = merge(&base.state, &[&right, &left], &LIMITS).expect("merge");
    assert_eq!(one.plain, "left shared right");
    assert_eq!(one.plain, two.plain);
    assert_eq!(one.state, two.state);

    let again = merge(&one.state, &[&left, &right, &left], &LIMITS).expect("merge");
    assert_eq!(again.plain, one.plain);
    assert_eq!(again.state, one.state);
}

#[test]
fn text_merge_keeps_pending_structs_until_their_dependency_arrives() {
    let writer = Writer::new(5);
    let first = writer.insert(0, "a");
    let second = writer.insert(1, "b");

    let waiting = merge(&[], &[&second], &LIMITS).expect("merge");
    assert!(waiting.pending);
    assert_eq!(waiting.plain, "");
    check_state(&waiting.state, &LIMITS).expect("pending state passes the scan");

    let complete = merge(&waiting.state, &[&first], &LIMITS).expect("merge");
    assert!(!complete.pending);
    assert_eq!(complete.plain, "ab");
}

#[test]
fn text_scan_rejects_every_truncated_prefix() {
    for update in sample_updates() {
        for end in 0..update.len() {
            let result = merge(&[], &[&update[..end]], &LIMITS);
            assert!(
                matches!(result, Err(TextError::Malformed(_))),
                "prefix of {end} bytes gave {result:?}"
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
    assert_eq!(
        merge(&[], &[&update], &LIMITS),
        Err(TextError::TrailingBytes)
    );
}

#[test]
fn text_scan_rejects_oversized_inputs_before_parsing() {
    let update = vec![0; LIMITS.max_update_bytes + 1];
    assert!(matches!(
        check_update(&update, &LIMITS),
        Err(TextError::Oversized { what: "update", .. })
    ));
    let state = vec![0; LIMITS.max_state_bytes + 1];
    assert!(matches!(
        merge(&state, &[], &LIMITS),
        Err(TextError::Oversized { what: "state", .. })
    ));
}

#[test]
fn text_merge_rejects_too_many_updates_and_too_much_input() {
    let update = Writer::new(1).insert(0, "x");
    let many = vec![update.as_slice(); LIMITS.max_updates + 1];
    assert!(matches!(
        merge(&[], &many, &LIMITS),
        Err(TextError::TooMany {
            what: "updates",
            ..
        })
    ));

    let tight = TextLimits {
        max_merge_bytes: update.len() * 2 - 1,
        ..LIMITS
    };
    assert!(matches!(
        merge(&[], &[&update, &update], &tight),
        Err(TextError::Oversized {
            what: "merge input",
            ..
        })
    ));

    let tight = TextLimits {
        max_merge_structs: 1,
        ..LIMITS
    };
    assert!(matches!(
        merge(&[], &[&update, &update], &tight),
        Err(TextError::TooMany {
            what: "structs in one merge",
            ..
        })
    ));
}

#[test]
fn text_merge_rejects_a_merged_state_above_its_bound() {
    let first = Writer::new(1).insert(0, "first writer text");
    let second = Writer::new(2).insert(0, "second writer text");
    let tight = TextLimits {
        max_state_bytes: first.len().max(second.len()),
        ..LIMITS
    };
    merge(&[], &[&first], &tight).expect("one writer fits");
    assert!(matches!(
        merge(&[], &[&first, &second], &tight),
        Err(TextError::Oversized {
            what: "merged state",
            ..
        })
    ));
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
        let merged = merge(&[], &refs, &LIMITS).expect("merge returns");
        assert!(merged.pending);
        assert_eq!(merged.plain, "");
        check_state(&merged.state, &LIMITS).expect("state passes the scan");
    }
}

#[test]
fn text_merge_accepts_unsorted_overlapping_and_distant_delete_ranges() {
    let base = merge(&[], &[&Writer::new(1).insert(0, "hello world")], &LIMITS).expect("base");
    let mut deletes = vec![0, 1, 1, 4];
    for (clock, len) in [(6, 5), (0, 2), (6, 5), (1_000_000, 7)] {
        var(&mut deletes, clock);
        var(&mut deletes, len);
    }
    check_update(&deletes, &LIMITS).expect("delete set passes the scan");
    let merged = merge(&base.state, &[&deletes], &LIMITS).expect("merge");
    assert_eq!(merged.plain, "llo ");
    assert!(merged.pending, "the distant range waits for its structs");
    check_state(&merged.state, &LIMITS).expect("state passes the scan");
}

#[test]
fn text_merge_accepts_an_author_sharing_the_scratch_client_id() {
    let zero = Writer::new(super::SCRATCH_CLIENT).insert(0, "zero");
    let one = Writer::new(1).insert(0, "one");
    let merged = merge(&[], &[&zero, &one], &LIMITS).expect("merge");
    assert_eq!(merged.plain.len(), "zeroone".len());
    assert!(merged.plain.contains("zero") && merged.plain.contains("one"));
    let again = merge(&merged.state, &[&zero], &LIMITS).expect("merge");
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
    let merged = merge(&[], &[&second, &first], &LIMITS).expect("merge");
    assert!(!merged.pending);
    assert_eq!(merged.plain, "héllo 😀 世界 👩‍💻");
    let reloaded = merge(&merged.state, &[&first, &second], &LIMITS).expect("reload");
    assert_eq!(reloaded.state, merged.state);
}

/// An update of `count` one-character root items without origins, split across two clients.
fn originless_items(count: u64) -> Vec<u8> {
    let mut out = vec![2];
    for (client, items) in [(1, count / 2), (1 << 40, count - count / 2)] {
        var(&mut out, items);
        var(&mut out, client);
        out.push(0);
        for _ in 0..items {
            out.push(4);
            out.push(1);
            string(&mut out, TEXT_ROOT);
            string(&mut out, "a");
        }
    }
    out.push(0);
    out
}

#[test]
fn text_merge_of_originless_items_at_the_struct_bound_finishes() {
    let per_item = 9;
    let header = 64;
    let count = ((LIMITS.max_update_bytes - header) / per_item).min(LIMITS.max_structs) as u64;
    let update = originless_items(count);
    let shape = check_update(&update, &LIMITS).expect("update passes the scan");
    let started = std::time::Instant::now();
    let result = merge(&[], &[&update], &LIMITS);
    eprintln!(
        "originless merge of {} structs took {:?}: {:?}",
        shape.structs,
        started.elapsed(),
        result.as_ref().map(|merged| merged.plain.len())
    );
    assert!(!matches!(result, Err(TextError::Panicked)));
}
