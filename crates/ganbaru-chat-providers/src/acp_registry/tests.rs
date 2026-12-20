use super::*;
use crate::acp::tests::support::TestDirectory;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

const NOW_MS: i64 = 1_800_000_000_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1_000;
const LINUX: [&str; 2] = ["linux-x86_64", "linux-x86_64-musl"];

fn entry(id: &str) -> Value {
    json!({
        "id": id,
        "name": "Sample agent",
        "version": "1.4.0",
        "description": "Writes code in the terminal.",
        "authors": ["Sample company"],
        "license": "MIT",
        "website": "https://example.com/agent",
        "icon": format!("{REGISTRY_FOLDER_URL}{id}.svg"),
        "distribution": { "npx": { "package": "@sample/agent-cli@1.4.0", "args": ["--acp"] } },
    })
}

fn with(mut entry: Value, pointer: &str, value: Value) -> Value {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    entry.pointer_mut(parent).unwrap()[key] = value;
    entry
}

fn index(agents: Vec<Value>) -> Value {
    json!({ "version": "1.0.0", "agents": agents, "extensions": [] })
}

fn ids(index: &Value) -> Vec<String> {
    parse_index(index)
        .unwrap()
        .into_iter()
        .map(|entry| entry.id)
        .collect()
}

fn unavailable() -> ChatResult<Vec<u8>> {
    Err(unreachable_registry())
}

/// Answers every request with `body` and counts the requests.
fn answering(
    body: &ChatResult<Vec<u8>>,
    requests: &'static AtomicUsize,
) -> impl Fn(String, usize) -> std::future::Ready<ChatResult<Vec<u8>>> {
    let body = body.clone();
    move |_, _| {
        requests.fetch_add(1, Ordering::SeqCst);
        std::future::ready(body.clone())
    }
}

fn counter() -> &'static AtomicUsize {
    Box::leak(Box::new(AtomicUsize::new(0)))
}

#[test]
fn a_bad_entry_is_left_out_and_the_others_stay() {
    let bad = [
        with(entry("bad"), "/id", json!("../escape")),
        with(entry("bad"), "/id", json!("a".repeat(65))),
        with(entry("bad"), "/name", json!("")),
        with(entry("bad"), "/name", json!("Sample\u{202e}tnega")),
        with(entry("bad"), "/name", json!("Sample\u{200b}agent")),
        with(entry("bad"), "/description", json!("line\nbreak")),
        with(entry("bad"), "/description", json!("a".repeat(1_001))),
        with(entry("bad"), "/description", Value::Null),
        with(entry("bad"), "/authors", json!("Sample company")),
        with(entry("bad"), "/website", json!("http://example.com")),
        with(
            entry("bad"),
            "/website",
            json!("https://user:secret@example.com"),
        ),
        with(entry("bad"), "/repository", json!("javascript:alert(1)")),
        with(entry("bad"), "/icon", json!("file:///etc/passwd")),
        with(entry("bad"), "/distribution", json!({})),
        with(entry("bad"), "/distribution/npx/args", json!(["a\u{7}"])),
        with(entry("bad"), "/distribution/npx/args", json!(vec!["a"; 33])),
        with(entry("bad"), "/distribution/npx/env", json!({ "A B": "1" })),
        with(entry("bad"), "/distribution/npx/env", json!({ "A": 1 })),
        json!("not an entry"),
    ];
    for bad in bad {
        assert_eq!(
            ids(&index(vec![entry("first"), bad.clone(), entry("last")])),
            ["first", "last"],
            "{bad}"
        );
    }
}

#[test]
fn a_package_names_one_published_version_and_never_an_option_or_a_command() {
    for package in [
        "agent",
        "agent@latest",
        "agent@^1.2.0",
        "agent@1.x",
        "agent@1",
        "--registry=https://evil.example@1.0.0",
        "agent;reboot@1.0.0",
        "agent $(reboot)@1.0.0",
        "@scope@1.0.0",
        "@scope/../agent@1.0.0",
        "git+https://example.com/agent@1.0.0",
    ] {
        let entry = with(entry("bad"), "/distribution/npx/package", json!(package));
        assert!(ids(&index(vec![entry])).is_empty(), "{package}");
    }
}

#[test]
fn an_id_used_twice_names_no_agent() {
    let repeated = with(entry("twice"), "/name", json!("Other agent"));
    // A repeated id counts even when one of its entries is unusable.
    let unusable = with(entry("other"), "/name", Value::Null);
    let index = index(vec![
        entry("twice"),
        repeated,
        entry("once"),
        entry("other"),
        unusable,
    ]);
    assert_eq!(ids(&index), ["once"]);
}

#[test]
fn an_index_of_another_format_or_size_is_refused_as_a_whole() {
    assert!(parse_index(&json!({ "version": "2.0.0", "agents": [] })).is_err());
    assert!(parse_index(&json!({ "agents": [] })).is_err());
    assert!(parse_index(&json!({ "version": "1.0.0", "agents": {} })).is_err());
    assert!(parse_index(&json!([])).is_err());
    let many = (0..501)
        .map(|number| entry(&format!("agent-{number}")))
        .collect();
    assert!(parse_index(&index(many)).is_err());
    // A minor version only adds members.
    assert!(parse_index(&json!({ "version": "1.7.0", "agents": [] })).is_ok());
}

fn download_entry(id: &str, platforms: &[&str], command: &str) -> Value {
    let targets = platforms
        .iter()
        .map(|platform| {
            let target = json!({
                "archive": "https://example.com/agent.tar.gz",
                "cmd": command,
                "args": ["acp"],
                "env": { "AGENT_MODE": "acp" },
            });
            ((*platform).to_string(), target)
        })
        .collect::<serde_json::Map<_, _>>();
    with(entry(id), "/distribution", json!({ "binary": targets }))
}

fn pick(
    agents: Vec<Value>,
    installed: &[(&str, &str)],
) -> (
    Vec<crate::models::AcpRegistryAgentRead>,
    Vec<crate::models::AcpRegistryFamilyAgentRead>,
) {
    let entries = parse_index(&index(agents)).unwrap();
    picker::picker_agents(&entries, &LINUX, &|program| {
        installed
            .iter()
            .find(|(name, _)| *name == program)
            .map(|(_, path)| (*path).to_string())
    })
}

#[test]
fn only_agents_for_this_platform_are_listed() {
    let (agents, _) = pick(
        vec![
            download_entry("glibc", &["linux-x86_64", "darwin-aarch64"], "./agent"),
            download_entry("static", &["linux-x86_64-musl"], "./agent"),
            download_entry("mac", &["darwin-aarch64"], "./agent"),
            download_entry("later", &["plan9-mips", "linux-x86_64"], "./agent"),
            entry("package"),
        ],
        &[],
    );
    let listed = agents
        .iter()
        .map(|agent| agent.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(listed, ["glibc", "static", "later", "package"]);
}

#[test]
fn an_agent_with_its_own_family_leads_to_that_family() {
    let (agents, family_agents) = pick(
        vec![
            entry("claude-acp"),
            entry("codex-acp"),
            entry("gemini"),
            entry("kiro"),
            // The unified CLI is the xAI family; the older agent stays a generic one.
            entry("grok-build"),
            entry("cursor"),
        ],
        &[],
    );
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].id, "cursor");
    let families = family_agents
        .iter()
        .map(|agent| agent.family_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(families, ["claude", "codex", "google", "kiro", "grok"]);
}

#[test]
fn a_package_offers_the_command_for_the_exact_version() {
    let uv = with(
        entry("python-agent"),
        "/distribution",
        json!({ "uvx": { "package": "python-agent==0.9.1" } }),
    );
    let (agents, _) = pick(vec![entry("sample"), uv], &[]);
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    assert_eq!(
        agents[0].install_command.as_deref(),
        Some(format!("{npm} install --global --ignore-scripts @sample/agent-cli@1.4.0").as_str())
    );
    assert_eq!(agents[0].program, "agent-cli");
    assert_eq!(agents[0].launch_arguments, ["--acp"]);
    assert_eq!(agents[0].installed_path, None);
    assert_eq!(
        agents[1].install_command.as_deref(),
        Some("uv tool install python-agent==0.9.1")
    );
}

#[test]
fn a_download_offers_no_command_and_keeps_its_launch_details() {
    let (agents, _) = pick(
        vec![download_entry(
            "pool",
            &["linux-x86_64"],
            "./dist/pool-linux-amd64",
        )],
        &[],
    );
    assert_eq!(agents[0].install_command, None);
    assert_eq!(agents[0].program, "pool");
    assert_eq!(agents[0].launch_arguments, ["acp"]);
    assert_eq!(agents[0].environment["AGENT_MODE"], "acp");
    assert_eq!(
        agents[0].page_url.as_deref(),
        Some("https://example.com/agent")
    );
}

#[test]
fn an_installed_program_is_found_under_its_likely_names() {
    let generic_name = with(
        entry("named-by-id"),
        "/distribution/npx/package",
        json!("@sample/cli@1.0.0"),
    );
    let (agents, _) = pick(
        vec![
            entry("sample"),
            generic_name,
            download_entry("pool", &["linux-x86_64"], "./pool-linux-amd64"),
            download_entry("absent", &["linux-x86_64"], "./absent"),
        ],
        &[
            ("agent", "/usr/bin/agent"),
            ("named-by-id", "/usr/bin/named-by-id"),
            ("pool-linux-amd64", "/opt/pool-linux-amd64"),
            ("cli", "/usr/bin/cli"),
        ],
    );
    let found = agents
        .iter()
        .map(|agent| agent.installed_path.as_deref())
        .collect::<Vec<_>>();
    assert_eq!(
        found,
        [
            Some("/usr/bin/agent"),
            Some("/usr/bin/named-by-id"),
            Some("/opt/pool-linux-amd64"),
            None
        ]
    );
}

#[test]
fn a_list_younger_than_a_day_is_read_without_the_network() {
    let directory = TestDirectory::new("registry-cache");
    let body = Ok(serde_json::to_vec(&index(vec![entry("sample")])).unwrap());
    let requests = counter();
    let read = |now_ms| {
        let fetch = answering(&body, requests);
        crate::test_block_on(load_snapshot(directory.path(), now_ms, fetch)).unwrap()
    };
    assert_eq!(read(NOW_MS).fetched_at_ms, NOW_MS);
    assert_eq!(read(NOW_MS + DAY_MS - 1).fetched_at_ms, NOW_MS);
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    assert_eq!(read(NOW_MS + DAY_MS).fetched_at_ms, NOW_MS + DAY_MS);
    // A clock that moved back leaves the age unknown, so the list is read again.
    assert_eq!(read(NOW_MS).fetched_at_ms, NOW_MS);
    assert_eq!(requests.load(Ordering::SeqCst), 3);
}

#[test]
fn an_unreachable_registry_shows_the_old_list_or_the_error() {
    let directory = TestDirectory::new("registry-offline");
    let read = |now_ms, body: ChatResult<Vec<u8>>| {
        let fetch = answering(&body, counter());
        crate::test_block_on(load_snapshot(directory.path(), now_ms, fetch))
    };
    let error = read(NOW_MS, unavailable()).err().unwrap();
    assert_eq!(error.code, ChatErrorCode::TransportUnavailable);
    assert!(error.recoverable);

    let body = serde_json::to_vec(&index(vec![entry("sample")])).unwrap();
    assert!(!read(NOW_MS, Ok(body)).unwrap().stale);
    let later = NOW_MS + DAY_MS * 3;
    for failure in [
        unavailable(),
        Ok(b"<html>".to_vec()),
        Ok(br#"{"version":"9.0.0","agents":[]}"#.to_vec()),
    ] {
        let old = read(later, failure).unwrap();
        assert!(old.stale);
        assert_eq!(old.fetched_at_ms, NOW_MS);
        assert_eq!(old.entries.len(), 1);
    }
}

#[test]
fn a_cache_of_another_schema_or_a_damaged_one_is_not_used() {
    let directory = TestDirectory::new("registry-schema");
    let cache = json!({
        "schemaVersion": CACHE_SCHEMA_VERSION + 1,
        "fetchedAtMs": NOW_MS,
        "index": index(vec![entry("sample")]),
    });
    for contents in [cache.to_string(), "{".to_string()] {
        std::fs::write(directory.path().join(INDEX_FILE), contents).unwrap();
        assert!(cached_snapshot(directory.path(), NOW_MS).is_none());
    }
}

#[test]
fn a_newer_version_comes_only_from_a_fresh_list() {
    let directory = TestDirectory::new("registry-update");
    let newer =
        |now_ms, id, version| newer_acp_registry_version(directory.path(), now_ms, id, version);
    assert_eq!(newer(NOW_MS, "sample", "1.0.0"), None);
    let cache = CachedIndex {
        schema_version: CACHE_SCHEMA_VERSION,
        fetched_at_ms: NOW_MS,
        index: index(vec![entry("sample")]),
    };
    write_cache(directory.path(), INDEX_FILE, &cache).unwrap();
    assert_eq!(newer(NOW_MS, "sample", "1.3.9").as_deref(), Some("1.4.0"));
    assert_eq!(newer(NOW_MS, "sample", "1.4.0"), None);
    assert_eq!(newer(NOW_MS, "sample", "2.0.0"), None);
    assert_eq!(newer(NOW_MS, "sample", "unknown"), None);
    assert_eq!(newer(NOW_MS, "absent", "1.0.0"), None);
    assert_eq!(newer(NOW_MS + DAY_MS, "sample", "1.3.9"), None);
}

const DRAWING: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><g fill="currentColor"><path d="M0 0h16v16z"/></g></svg>"#;

#[test]
fn an_icon_only_draws_shapes() {
    assert_eq!(checked_icon(DRAWING.as_bytes()).as_deref(), Some(DRAWING));
    let declared = format!("<?xml version=\"1.0\"?>\n{DRAWING}\n");
    assert_eq!(checked_icon(declared.as_bytes()).as_deref(), Some(DRAWING));
    let gradient = DRAWING.replace("currentColor", "url(#shade)");
    assert!(checked_icon(gradient.as_bytes()).is_some());

    for part in [
        "<script>alert(1)</script>",
        "<foreignObject><p>text</p></foreignObject>",
        "<image href=\"https://example.com/pixel.png\"/>",
        "<use xlink:href=\"#a\"/>",
        "<style>@import 'https://example.com'</style>",
        "<!-- note -->",
        "<!ENTITY a \"b\">",
        "<path fill=\"url(https://example.com/#a)\"/>",
        "<text>&entity;</text>",
        "<svg:script/>",
    ] {
        let icon = DRAWING.replace("</svg>", &format!("{part}</svg>"));
        assert_eq!(checked_icon(icon.as_bytes()), None, "{part}");
    }
    assert_eq!(checked_icon(b"<html></html>"), None);
    assert_eq!(checked_icon(&[0xff, 0xfe]), None);
    let padding = " ".repeat(MAX_ICON_BYTES);
    assert_eq!(checked_icon(format!("{DRAWING}{padding}").as_bytes()), None);
}

#[test]
fn icons_are_read_once_per_list_and_only_from_the_registry() {
    let directory = TestDirectory::new("registry-icons");
    let elsewhere = with(
        entry("elsewhere"),
        "/icon",
        json!("https://example.com/icon.svg"),
    );
    let climbing = with(
        entry("climbing"),
        "/icon",
        json!(format!("{REGISTRY_FOLDER_URL}../../../other.svg")),
    );
    let cache = CachedIndex {
        schema_version: CACHE_SCHEMA_VERSION,
        fetched_at_ms: NOW_MS,
        index: index(vec![entry("sample"), elsewhere, climbing]),
    };
    let requests = counter();
    let read = |body: ChatResult<Vec<u8>>| {
        crate::test_block_on(load_icons(directory.path(), answering(&body, requests)))
    };
    assert!(read(Ok(DRAWING.into())).is_err());
    write_cache(directory.path(), INDEX_FILE, &cache).unwrap();

    assert!(read(unavailable()).unwrap().is_empty());
    for _ in 0..2 {
        let icons = read(Ok(DRAWING.into())).unwrap();
        assert_eq!(icons.keys().collect::<Vec<_>>(), ["sample"]);
    }
    assert_eq!(requests.load(Ordering::SeqCst), 2);
}
