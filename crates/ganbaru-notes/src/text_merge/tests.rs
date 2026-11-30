use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;

const PAGE: &str = "10000000-0000-4000-8000-000000000001";

fn annotations(bold: bool) -> Value {
    json!({
        "bold": bold,
        "italic": false,
        "strikethrough": false,
        "underline": false,
        "code": false,
        "color": "default",
    })
}

fn run(content: &str, bold: bool, link: Option<&str>) -> Value {
    json!({
        "type": "text",
        "text": { "content": content, "link": link.map(|url| json!({ "url": url })) },
        "annotations": annotations(bold),
        "plain_text": content,
        "href": link,
    })
}

fn plain(content: &str) -> Value {
    run(content, false, None)
}

fn bold(content: &str) -> Value {
    run(content, true, None)
}

fn mention(page: &str) -> Value {
    json!({
        "type": "mention",
        "mention": { "type": "page", "page": { "id": page } },
        "annotations": annotations(false),
        "plain_text": "",
        "href": null,
    })
}

fn equation(expression: &str) -> Value {
    json!({
        "type": "equation",
        "equation": { "expression": expression },
        "annotations": annotations(false),
        "plain_text": expression,
        "href": null,
    })
}

/// The canonical encoding of a text object, whatever order `json!` keeps keys in.
fn encode(value: &Value) -> String {
    canonical_json(value).unwrap()
}

fn rich(items: &[Value]) -> String {
    encode(&json!({ "rich_text": items }))
}

fn text(content: &str) -> String {
    rich(&[plain(content)])
}

/// Merges both ways and requires one answer.
fn merge(base: &str, left: &str, right: &str) -> MergeOutcome {
    let merged = merge_block_text(base, left, right);
    assert_eq!(
        merged,
        merge_block_text(base, right, left),
        "the sides are interchangeable"
    );
    merged
}

fn merged(value: String) -> MergeOutcome {
    MergeOutcome::Merged(value)
}

fn abstained(reason: AbstainReason) -> MergeOutcome {
    MergeOutcome::Abstained(reason)
}

#[test]
fn disjoint_word_edits_merge() {
    assert_eq!(
        merge(
            &text("The quick brown fox jumps."),
            &text("A quick brown fox jumps."),
            &text("The quick brown fox sleeps.")
        ),
        merged(text("A quick brown fox sleeps."))
    );
    assert_eq!(
        merge(
            &text("one two three"),
            &text("zero one two three"),
            &text("one two three four")
        ),
        merged(text("zero one two three four"))
    );
    assert_eq!(
        merge(
            &text("one two three four five"),
            &text("two three four five"),
            &text("one two three four six")
        ),
        merged(text("two three four six"))
    );
}

#[test]
fn overlapping_edits_abstain() {
    for (base, left, right) in [
        ("one two three", "one 2 three", "one II three"),
        ("one two three", "one three", "one 2 three"),
        ("meet at 10:30", "meet at 11:30", "meet at 10:45"),
        ("one", "one more", "one else"),
        ("", "left", "right"),
    ] {
        assert_eq!(
            merge(&text(base), &text(left), &text(right)),
            abstained(AbstainReason::Overlap),
            "{base:?}"
        );
    }
}

#[test]
fn the_same_edit_on_both_sides_merges_with_another() {
    assert_eq!(
        merge(
            &text("one two three four five"),
            &text("one 2 three four five"),
            &text("one 2 three four 5")
        ),
        merged(text("one 2 three four 5"))
    );
}

#[test]
fn equal_content_gives_equal_bytes() {
    let base = text("one two three four");
    let left = rich(&[plain("1"), plain(""), plain(" two"), plain(" three four")]);
    let right = text("one two three 4");
    assert_eq!(merge(&base, &left, &right), merged(text("1 two three 4")));

    // Key order, absent nulls, and whitespace do not reach the output.
    let loose = r#"{ "rich_text": [ {
        "plain_text": "1 two three four", "type": "text",
        "annotations": {"color":"default","bold":false,"code":false,"italic":false,
            "underline":false,"strikethrough":false},
        "text": {"content":"1 two three four"} } ] }"#;
    assert_eq!(merge(&base, loose, &right), merged(text("1 two three 4")));
    assert_eq!(merge(&base, loose, &base), merged(text("1 two three four")));
    assert_eq!(
        merge(&base, loose, &text("1 two three four")),
        merged(text("1 two three four"))
    );
}

#[test]
fn mentions_and_equations_are_atomic() {
    let base = rich(&[
        plain("see "),
        mention(PAGE),
        plain(" and "),
        equation("a+b"),
        plain(" end"),
    ]);
    let moved_mention = "10000000-0000-4000-8000-000000000002";
    let left = rich(&[
        plain("see "),
        mention(moved_mention),
        plain(" and "),
        equation("a+b"),
        plain(" end"),
    ]);
    let right = rich(&[
        plain("see "),
        mention(PAGE),
        plain(" and "),
        equation("a+c"),
        plain(" end"),
    ]);
    assert_eq!(
        merge(&base, &left, &right),
        merged(rich(&[
            plain("see "),
            mention(moved_mention),
            plain(" and "),
            equation("a+c"),
            plain(" end"),
        ]))
    );
    let other = rich(&[
        plain("see "),
        mention(PAGE),
        plain(" and "),
        equation("b+b"),
        plain(" end"),
    ]);
    assert_eq!(
        merge(&base, &right, &other),
        abstained(AbstainReason::Overlap)
    );
}

#[test]
fn annotations_belong_to_their_word() {
    let base = text("one two three four");
    let bold_two = rich(&[plain("one "), bold("two"), plain(" three four")]);
    assert_eq!(
        merge(&base, &bold_two, &text("one two three 4")),
        merged(rich(&[plain("one "), bold("two"), plain(" three 4")]))
    );
    assert_eq!(
        merge(&base, &bold_two, &text("one 2 three four")),
        abstained(AbstainReason::Overlap)
    );
    let bold_both = rich(&[plain("one "), bold("two"), plain(" three "), bold("four")]);
    assert_eq!(merge(&base, &bold_two, &bold_both), merged(bold_both));
}

#[test]
fn a_word_split_by_formats_never_merges_inside() {
    let base = rich(&[plain("10:"), bold("30"), plain(" call")]);
    let left = rich(&[plain("11:"), bold("30"), plain(" call")]);
    let right = rich(&[plain("10:"), bold("45"), plain(" call")]);
    assert_eq!(
        merge(&base, &left, &right),
        abstained(AbstainReason::Overlap)
    );
}

#[test]
fn an_unchanged_piece_inside_a_formatted_word_does_not_separate_edits() {
    for (start, middle, end, new_start, new_end) in [
        ("10", ":", "30", "11", "45"),
        ("un", "believ", "able", "dis", "ing"),
    ] {
        let word = |start: &str, end: &str| rich(&[plain(start), bold(middle), plain(end)]);
        assert_eq!(
            merge(
                &word(start, end),
                &word(new_start, end),
                &word(start, new_end)
            ),
            abstained(AbstainReason::Overlap),
            "{start}{middle}{end}"
        );
        // One edit inside the word still merges with an edit of another word.
        let sentence =
            |start: &str, last: &str| rich(&[plain(start), bold(middle), plain(end), plain(last)]);
        assert_eq!(
            merge(
                &sentence(start, " and more"),
                &sentence(new_start, " and more"),
                &sentence(start, " and less")
            ),
            merged(rich(&[
                plain(new_start),
                bold(middle),
                plain(&format!("{end} and less"))
            ]))
        );
    }
}

#[test]
fn a_word_one_side_joined_counts_as_a_whole() {
    // The left side joins the two base words, so the first one is part of its edit.
    assert_eq!(
        merge(
            &rich(&[plain("one"), bold(" "), plain("two")]),
            &rich(&[plain("one"), bold("-"), plain("two")]),
            &rich(&[plain("1"), bold(" "), plain("two")])
        ),
        abstained(AbstainReason::Overlap)
    );
}

#[test]
fn edits_that_together_form_a_new_word_abstain() {
    // Around a stable colon, one side writes the hour and the other the minutes.
    assert_eq!(
        merge(
            &rich(&[mention(PAGE), plain(": "), equation("a+b")]),
            &rich(&[plain("10: "), equation("a+b")]),
            &rich(&[mention(PAGE), plain(":30 "), equation("a+b")]),
        ),
        abstained(AbstainReason::Overlap)
    );
}

#[test]
fn links_belong_to_their_word() {
    let linked = |url: &str, end: &str| {
        rich(&[
            plain("see "),
            run("this", false, Some(url)),
            plain(&format!(" page {end}")),
        ])
    };
    let base = linked("https://a.example/", "now");
    assert_eq!(
        merge(
            &base,
            &linked("https://b.example/", "now"),
            &linked("https://a.example/", "later")
        ),
        merged(linked("https://b.example/", "later"))
    );
    assert_eq!(
        merge(
            &base,
            &linked("https://b.example/", "now"),
            &linked("https://c.example/", "now")
        ),
        abstained(AbstainReason::Overlap)
    );
}

#[test]
fn a_text_run_with_another_plain_text_is_atomic() {
    let odd = |content: &str| {
        let mut item = plain(content);
        item["plain_text"] = json!("label");
        item
    };
    let base = rich(&[odd("one two three"), plain(" end")]);
    assert_eq!(
        merge(
            &base,
            &rich(&[odd("1 two three"), plain(" end")]),
            &rich(&[odd("one two 3"), plain(" end")])
        ),
        abstained(AbstainReason::Overlap)
    );
    assert_eq!(
        merge(
            &base,
            &rich(&[odd("1 two three"), plain(" end")]),
            &rich(&[odd("one two three"), plain(" finish")])
        ),
        merged(rich(&[odd("1 two three"), plain(" finish")]))
    );
}

#[test]
fn unknown_run_fields_survive_a_merge() {
    let tagged = |content: &str| {
        let mut item = plain(content);
        item["source_key"] = json!({ "b": 1, "a": [null, true] });
        item["text"]["source_key"] = json!("kept");
        item
    };
    assert_eq!(
        merge(
            &rich(&[tagged("one two three")]),
            &rich(&[tagged("1 two three")]),
            &rich(&[tagged("one two 3")])
        ),
        merged(rich(&[tagged("1 two 3")]))
    );
}

#[test]
fn rich_text_and_caption_merge_independently() {
    let block = |body: &str, caption: &str| {
        encode(&json!({ "rich_text": [plain(body)], "caption": [plain(caption)] }))
    };
    let base = block("let a = 1;", "old caption");
    assert_eq!(
        merge(
            &base,
            &block("let a = 2;", "old caption"),
            &block("let a = 1;", "new caption")
        ),
        merged(block("let a = 2;", "new caption"))
    );
    assert_eq!(
        merge(
            &base,
            &block("let a = 2;", "some caption"),
            &block("let a = 1;", "new caption")
        ),
        abstained(AbstainReason::Overlap)
    );
}

#[test]
fn cells_abstain_unless_one_side_is_unchanged() {
    let row =
        |first: &str, second: &str| encode(&json!({ "cells": [[plain(first)], [plain(second)]] }));
    let base = row("a", "b");
    let left = row("x", "b");
    assert_eq!(
        merge(&base, &left, &row("a", "y")),
        abstained(AbstainReason::CellsDiffer)
    );
    assert_eq!(merge(&base, &left, &base), merged(left.clone()));
    assert_eq!(merge(&base, &left, &left), merged(left));

    let with_cells =
        |body: &str| encode(&json!({ "rich_text": [plain(body)], "cells": [[plain("a")]] }));
    assert_eq!(
        merge(
            &with_cells("one two three"),
            &with_cells("1 two three"),
            &with_cells("one two 3")
        ),
        merged(with_cells("1 two 3"))
    );
}

#[test]
fn a_different_key_set_abstains_unless_one_side_is_unchanged() {
    let base = text("one two three");
    let captioned = encode(&json!({ "rich_text": [plain("one two three")], "caption": [] }));
    assert_eq!(
        merge(&base, &captioned, &text("one two 3")),
        abstained(AbstainReason::KeysDiffer)
    );
    assert_eq!(merge(&base, "{}", &base), merged("{}".to_string()));
    assert_eq!(
        merge(&base, "{}", &captioned),
        abstained(AbstainReason::KeysDiffer)
    );
    assert_eq!(merge("{}", &base, "{}"), merged(base));
}

#[test]
fn malformed_inputs_abstain_in_every_position() {
    let good = text("one two three");
    let other = text("one two 3");
    let mut fraction = plain("one");
    fraction["source_key"] = json!(0.5);
    let mut empty_fraction = plain("");
    empty_fraction["source_key"] = json!(0.5);
    let mut labelled = mention(PAGE);
    labelled["plain_text"] = json!("Secret title");
    let mut no_annotations = plain("one");
    no_annotations["annotations"] = json!({});
    for (bad, reason) in [
        (String::new(), AbstainReason::Malformed),
        ("[]".to_string(), AbstainReason::Malformed),
        ("{} {}".to_string(), AbstainReason::Malformed),
        (
            format!("{}{}", "[".repeat(4096), "]".repeat(4096)),
            AbstainReason::Malformed,
        ),
        (r#"{"title":[]}"#.to_string(), AbstainReason::Malformed),
        (
            r#"{"rich_text":null}"#.to_string(),
            AbstainReason::Malformed,
        ),
        (r#"{"caption":{}}"#.to_string(), AbstainReason::Malformed),
        (r#"{"cells":[{}]}"#.to_string(), AbstainReason::Malformed),
        (
            r#"{"rich_text":[1]}"#.to_string(),
            AbstainReason::InvalidRichText,
        ),
        (
            r#"{"cells":[[{"type":"file"}]]}"#.to_string(),
            AbstainReason::InvalidRichText,
        ),
        (
            json!({ "rich_text": [fraction] }).to_string(),
            AbstainReason::Malformed,
        ),
        (
            json!({ "rich_text": [empty_fraction] }).to_string(),
            AbstainReason::Malformed,
        ),
        (
            json!({ "rich_text": [labelled] }).to_string(),
            AbstainReason::InvalidRichText,
        ),
        (
            json!({ "rich_text": [no_annotations] }).to_string(),
            AbstainReason::InvalidRichText,
        ),
        (
            json!({ "rich_text": [run("x", false, Some("javascript:alert(1)"))] }).to_string(),
            AbstainReason::InvalidRichText,
        ),
        (
            format!("{{}}{}", " ".repeat(MAX_BLOCK_TEXT_BYTES)),
            AbstainReason::TooLarge,
        ),
    ] {
        let label = bad.chars().take(80).collect::<String>();
        assert_eq!(merge(&bad, &good, &other), abstained(reason), "{label}");
        assert_eq!(merge(&good, &bad, &other), abstained(reason), "{label}");
        assert_eq!(merge(&bad, &bad, &bad), abstained(reason), "{label}");
    }
}

#[test]
fn private_parser_keys_abstain_wherever_they_are() {
    let good = text("one two three");
    let other = text("one two 3");
    let item = plain("one").to_string();
    let fields = item.strip_prefix('{').unwrap();
    for key in [
        "$serde_json::private::RawValue",
        "$serde_json::private::Number",
        "\x5cu0024serde_json::private::RawValue",
        "$serde_json::\x5cu0070rivate::RawValue",
        "\x5cu0024serde_json::private::Number",
    ] {
        for value in [r#""[1]""#, r#""5""#, "5", "{}"] {
            let object = format!(r#"{{"{key}":{value}}}"#);
            for bad in [
                object.clone(),
                format!(r#"{{"rich_text":{object}}}"#),
                format!(r#"{{"rich_text":[{object}]}}"#),
                format!(r#"{{"rich_text":[{{"source_key":{object},{fields}]}}"#),
                format!(r#"{{"rich_text":[{{"source_key":{{"a":1,"{key}":{value}}},{fields}]}}"#),
            ] {
                assert_eq!(
                    merge(&bad, &good, &other),
                    abstained(AbstainReason::Malformed),
                    "{bad}"
                );
                assert_eq!(
                    merge(&good, &bad, &good),
                    abstained(AbstainReason::Malformed),
                    "{bad}"
                );
            }
        }
    }
}

#[test]
fn a_raw_value_key_cannot_restart_the_depth_limit() {
    // Each level is a string that a raw value parser would parse again from depth zero.
    let mut nested = "1".to_string();
    for _ in 0..10 {
        nested = format!(
            "{}{{\"$serde_json::private::RawValue\":{}}}{}",
            "[".repeat(20),
            Value::String(nested),
            "]".repeat(20)
        );
    }
    assert!(nested.len() < MAX_BLOCK_TEXT_BYTES);
    let bad = format!(r#"{{"rich_text":[{{"source_key":{nested}}}]}}"#);
    assert_eq!(merge(&bad, &bad, &bad), abstained(AbstainReason::Malformed));
}

#[test]
fn a_result_above_the_block_bound_abstains() {
    let word = "x".repeat(MAX_BLOCK_TEXT_BYTES / 3);
    let base = text("a b c");
    let left = text(&format!("{word} a b c"));
    let right = text(&format!("a b c {word}"));
    assert_eq!(
        merge(&base, &left, &base),
        merged(left.clone()),
        "one side fits"
    );
    assert_eq!(
        merge(&base, &left, &right),
        abstained(AbstainReason::TooLarge)
    );
}

#[test]
fn a_paragraph_replaced_past_the_distance_cap_abstains() {
    let words = |prefix: &str| {
        (0..MAX_EDIT_DISTANCE)
            .map(|index| format!("{prefix}{index}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(
        merge(
            &text(&words("a")),
            &text(&words("b")),
            &text(&format!("{} end", words("a")))
        ),
        abstained(AbstainReason::TooManyEdits)
    );
}

/// Small deterministic generator, so a failure repeats.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(bound).unwrap()).unwrap()
    }

    fn item(&mut self) -> Value {
        const WORDS: [&str; 9] = [
            "one",
            "two",
            " ",
            " ",
            "three ",
            ", ",
            "caf\u{e9}",
            "10:30",
            "\u{1f600}",
        ];
        match self.below(12) {
            0 => mention(PAGE),
            1 => equation("a+b"),
            2 => run(
                WORDS[self.below(WORDS.len())],
                false,
                Some("https://a.example/"),
            ),
            3 | 4 => bold(WORDS[self.below(WORDS.len())]),
            _ => plain(WORDS[self.below(WORDS.len())]),
        }
    }

    fn items(&mut self) -> Vec<Value> {
        (0..self.below(14)).map(|_| self.item()).collect()
    }

    fn edited(&mut self, items: &[Value]) -> Vec<Value> {
        let mut items = items.to_vec();
        for _ in 0..1 + self.below(2) {
            let at = self.below(items.len() + 1);
            match self.below(3) {
                0 if at < items.len() => {
                    items.remove(at);
                }
                1 if at < items.len() => items[at] = self.item(),
                _ => {
                    let item = self.item();
                    items.insert(at, item);
                }
            }
        }
        items
    }
}

/// Every token of a text object, rendered on its own.
fn token_set(encoded: &str) -> HashSet<String> {
    let mut table = TokenTable::default();
    let parsed = BlockText::parse(encoded, &mut table).unwrap();
    parsed
        .rich_text
        .into_iter()
        .flat_map(|runs| runs.ids)
        .map(|id| table.render(&[id]).unwrap())
        .collect()
}

fn canonical(encoded: &str) -> String {
    let mut table = TokenTable::default();
    let parsed = BlockText::parse(encoded, &mut table).unwrap();
    parsed.encode(&table).unwrap()
}

#[test]
fn random_edits_keep_the_merge_laws() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut merges = 0;
    for _ in 0..400 {
        let items = random.items();
        let left_items = random.edited(&items);
        let right_items = random.edited(&items);
        let (base, left, right) = (rich(&items), rich(&left_items), rich(&right_items));
        assert_eq!(merge(&base, &left, &base), merged(canonical(&left)));
        assert_eq!(merge(&base, &left, &left), merged(canonical(&left)));
        assert_eq!(canonical(&canonical(&left)), canonical(&left));

        match merge(&base, &left, &right) {
            MergeOutcome::Merged(output) => {
                merges += 1;
                assert_eq!(
                    canonical(&output),
                    output,
                    "the output is already canonical"
                );
                let mut allowed = token_set(&left);
                allowed.extend(token_set(&right));
                let tokens = token_set(&output);
                assert!(
                    tokens.is_subset(&allowed),
                    "{base}\n{left}\n{right}\n{output}"
                );
            }
            MergeOutcome::Abstained(reason) => assert_eq!(reason, AbstainReason::Overlap),
        }
    }
    assert!(merges > 40, "only {merges} of the random edits merged");
}

/// Random text whose format changes inside words, as characters that are bold or not.
fn random_characters(random: &mut Random, length: usize) -> Vec<(char, bool)> {
    const CHARACTERS: [char; 8] = ['a', 'b', '1', ':', '-', ' ', ' ', '\u{4e2d}'];
    (0..length)
        .map(|_| {
            (
                CHARACTERS[random.below(CHARACTERS.len())],
                random.below(2) == 0,
            )
        })
        .collect()
}

fn rich_characters(characters: &[(char, bool)]) -> String {
    let items: Vec<Value> = characters
        .chunk_by(|a, b| a.1 == b.1)
        .map(|chunk| {
            let content: String = chunk.iter().map(|(character, _)| character).collect();
            run(&content, chunk[0].1, None)
        })
        .collect();
    rich(&items)
}

/// The segments of formatted text, found from the characters and not from the tokens.
fn formatted_segments(characters: &[(char, bool)]) -> HashSet<Vec<(char, bool)>> {
    let content: String = characters.iter().map(|(character, _)| character).collect();
    let mut rest = characters;
    segments::segments(&content)
        .into_iter()
        .map(|range| {
            let (segment, after) = rest.split_at(content[range].chars().count());
            rest = after;
            segment.to_vec()
        })
        .collect()
}

fn characters_of(encoded: &str) -> Vec<(char, bool)> {
    let value: Value = serde_json::from_str(encoded).unwrap();
    value["rich_text"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|item| {
            let bold = item["annotations"]["bold"].as_bool().unwrap();
            item["plain_text"]
                .as_str()
                .unwrap()
                .chars()
                .map(move |character| (character, bold))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn random_formatted_splits_never_merge_into_a_new_segment() {
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    let mut merges = 0;
    for _ in 0..1500 {
        let length = 4 + random.below(16);
        let base = random_characters(&mut random, length);
        let mut edited = || {
            let mut side = base.clone();
            for _ in 0..1 + random.below(2) {
                let start = random.below(side.len() + 1);
                let end = (start + random.below(3)).min(side.len());
                let inserted = random.below(3);
                let inserted = random_characters(&mut random, inserted);
                side.splice(start..end, inserted);
            }
            side
        };
        let (left, right) = (edited(), edited());
        let outcome = merge(
            &rich_characters(&base),
            &rich_characters(&left),
            &rich_characters(&right),
        );
        match outcome {
            MergeOutcome::Merged(output) => {
                merges += 1;
                assert_eq!(canonical(&output), output);
                let mut allowed = formatted_segments(&base);
                allowed.extend(formatted_segments(&left));
                allowed.extend(formatted_segments(&right));
                let found = formatted_segments(&characters_of(&output));
                assert!(
                    found.is_subset(&allowed),
                    "{base:?}\n{left:?}\n{right:?}\n{output}"
                );
            }
            MergeOutcome::Abstained(reason) => assert_eq!(reason, AbstainReason::Overlap),
        }
    }
    assert!(merges > 100, "only {merges} of the random edits merged");
}

/// Far above what a bounded merge takes in a test build on a loaded machine, and far below what an
/// unbounded one would take.
const TIME_BOUND: Duration = Duration::from_secs(20);

fn assert_bounded(base: &str, left: &str, right: &str) -> MergeOutcome {
    let started = Instant::now();
    let outcome = merge(base, left, right);
    let elapsed = started.elapsed();
    assert!(elapsed < TIME_BOUND, "the merge took {elapsed:?}");
    outcome
}

#[test]
fn hostile_full_size_blocks_stay_bounded() {
    // As many one-token runs as fit, every format different from the one before.
    let runs = |offset: usize| {
        let mut items = Vec::new();
        let mut size = 64;
        loop {
            let index = items.len();
            let item = run(&format!("w{} ", index * 2 + offset), index % 2 == 0, None);
            size += item.to_string().len() + 1;
            if size > MAX_BLOCK_TEXT_BYTES {
                return rich(&items);
            }
            items.push(item);
        }
    };
    let (base, left, right) = (runs(0), runs(1), runs(100));
    assert!(base.len() > MAX_BLOCK_TEXT_BYTES * 9 / 10);
    assert_eq!(
        assert_bounded(&base, &left, &right),
        abstained(AbstainReason::TooManyEdits)
    );

    // As many tokens as fit in one run, all different from side to side or all alike.
    let count = MAX_BLOCK_TEXT_BYTES / 5;
    let repeated = |pair: &str| text(&pair.repeat(count));
    assert_eq!(
        assert_bounded(&repeated("a "), &repeated("b "), &repeated("c ")),
        abstained(AbstainReason::TooManyTokens)
    );
    let long = "a ".repeat(count);
    let outcome = assert_bounded(
        &text(&long),
        &text(&format!("x {long}")),
        &text(&format!("{long}x")),
    );
    assert_eq!(outcome, merged(text(&format!("x {long}x"))));
    let outcome = assert_bounded(
        &text(&long),
        &text(&format!("{long}a ")),
        &text(&format!("{long}a a ")),
    );
    assert_eq!(outcome, abstained(AbstainReason::Overlap));
}

#[test]
fn the_most_expensive_search_within_the_caps_stays_bounded() {
    // Few distinct words make long partial matches on every diagonal of the search.
    let mut random = Random(7);
    let mut words = |count: usize| {
        (0..count)
            .map(|_| if random.below(2) == 0 { "a " } else { "b " })
            .collect::<String>()
    };
    let half = MAX_MIDDLE_TOKENS / 2 - 1;
    let (base, left, right) = (
        text(&format!("x {}x", words(half - 2))),
        text(&format!("y {}y", words(half - 2))),
        text(&format!("z {}z", words(half - 2))),
    );
    assert!(matches!(
        assert_bounded(&base, &left, &right),
        MergeOutcome::Abstained(AbstainReason::TooManyEdits)
    ));
}
