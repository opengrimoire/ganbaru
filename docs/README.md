# Documentation

Ganbaru documentation describes what the app is meant to be and why the team made its important decisions. The folders group documents by the kind of decision they record. Start here instead of opening the largest specification directly.

## Start here

| Area | Read this first | Purpose |
| --- | --- | --- |
| Product | [Product direction](product/README.md) | Product identity, principles, scope, and system ownership |
| Features | [Feature index](features/README.md) | Current capability status and user-facing feature contracts |
| Roadmap | [Roadmap](ROADMAP.md) | Remaining work, dependencies, and deferred areas |
| Architecture | [Architecture](architecture/README.md) | Current system boundaries, technology choices, and platform composition |
| Platforms | [Platforms](platforms/README.md) | Platform capabilities, permissions, native services, and release validation |
| Data | [Data index](data/README.md) | Sources of truth, schema domains, invariants, hazards, security, and sync |
| Algorithms | [Algorithm index](algorithms/README.md) | Stable pure-logic rules and worked examples |
| Interoperability | [Interoperability](interop/README.md) | Standards scope, preservation, conformance, and client behavior |
| Performance | [Performance](performance/README.md) | Measurement rules, benchmark harness, and recorded results |
| Testing | [Testing](testing/README.md) | Validation gates, test design, and resource constraints |
| Project operations | [Operations](operations/README.md) | Repository rules, releases, and release notes |
| GPUI | [Why Tauri and Svelte, and when GPUI](gpui/README.md) | Reasons for the current framework and the planned desktop rewrite |

## Status language

Feature documents can describe both shipped behavior and the intended end state. Use these labels, so readers do not have to guess which is which:

- **Implemented:** present in the current repository and available on the stated platform.
- **Partial:** a useful slice exists, but the documented feature still has material gaps.
- **Planned:** accepted product direction with no complete user-facing implementation.
- **Deferred:** intentionally outside the active delivery sequence.
- **Reference:** a normative rule, decision, standard, or historical measurement. It is not a feature-status claim.

A feature's main document states its current status in one sentence near the beginning. Target behavior belongs in clearly named sections such as `Target behavior`, `Planned work`, or `Open decisions`.

## Where information belongs

- `product/` explains what Ganbaru is, why it exists, and which system owns each cross-feature responsibility.
- `features/` specifies user-facing behavior. Large domains have one `README.md` and a small set of focused supporting documents.
- `architecture/` describes code boundaries and durable technology decisions. Exact dependency versions remain authoritative in manifests.
- `data/` describes sources of truth, durable storage, authorization, and cross-domain invariants. Exact SQL remains authoritative in migrations.
- `algorithms/` contains logic that should remain understandable independently of UI and persistence code.
- `interop/` records external standards, preservation rules, fixtures, and client observations.
- `platforms/` records operating-system capabilities, lifecycle, permissions, native services, and acceptance requirements.
- `performance/` separates methodology from immutable recorded measurements.
- `testing/` defines validation gates, infrastructure, test design, and manual acceptance matrices.
- `operations/` contains contributor and maintainer procedures.
- `development/` contains small contributor-facing implementation references.
- `gpui/` explains the current interface framework and the planned desktop rewrite with GPUI.

## Writing style

Docs use simplified technical English, based on the writing rules of ASD-STE100. The word dictionary of that specification does not apply. The rules cover hand-written markdown: this folder, `README.md`, and `CONTRIBUTING.md`. They do not cover code comments, generated files, recorded benchmark rows, or dated decision records.

- **Summary first:** a document starts with at most five sentences that say what it covers and what the reader must know.
- **Short sentences:** one idea per sentence. An instruction has at most 20 words. A description has at most 25 words.
- **Short paragraphs:** one topic per paragraph, and at most six sentences.
- **Active voice:** name who or what acts. Write "the anchor signs the entry", not "the entry is signed".
- **Present tense:** describe what the app does now. Use a clearly named section for planned behavior.
- **Instructions:** write each one as a command, with one action per sentence.
- **Lists:** use a list for steps, conditions, and four or more parallel items. Use a table to compare things.
- **One term per meaning:** use the same word each time, and the domain vocabulary. Define a term where it first appears.
- **Common words:** write "use" and "start", not "utilize" and "initiate".
- **Noun chains:** do not put more than three nouns in a row.
- **Parentheses:** when the content matters, give it its own sentence. When it does not matter, delete it.
- **Rule before reason:** state the rule first, then add one short reason when the rule is not obvious.

Code, commands, identifiers, quoted UI text, and terms of external standards keep their exact form. Apply these rules to the text you add or edit, and correct nearby violations in the same file.

## Maintenance rules

Docs record intent, not a transcript of development. Write down:

- The intended behavior.
- The boundaries and invariants that future changes must keep.
- The reason for each decision that would otherwise prompt "why do we do it this way?".

Source code, manifests, migrations, and generated platform projects own the exact implementation shape.

Do not add to the docs for every change. Update a document only when the change alters:

- Intended behavior.
- A user-facing guarantee.
- A source of truth.
- A security or authorization boundary.
- A status claim.
- An important decision.

A bug fix, refactor, rename, visual tweak, or performance tuning usually needs no doc change.

Keep out of the docs:

- Micro-interaction detail such as keystroke edge cases, hover or animation behavior, and pixel values, unless it is a deliberate product contract.
- Implementation tours of private modules, helper names, or step-by-step code flow.
- Mid-development notes, changelog-style history, and "X was removed or replaced" narration. Describe the current intended state. Keep a short "why not X" only when it explains an important decision.
- Repeated "pending acceptance" notes. State acceptance gaps once in the owning feature, platform, or testing document.
- Compatibility or migration narration for internal formats. There are no external users yet, so only the current format is documented.

Avoid repeating the same contract in multiple places. Choose one normative document and link to it:

- Feature docs own user behavior.
- Data docs own persistence and authorization rules.
- Algorithm docs own pure decision rules.
- The roadmap owns delivery order, not feature design.

Split a document when it combines independent audiences or workflows, not only because it is long. A conformance checklist or decision log can remain one file when splitting would make it harder to use.

When a status claim changes, update the feature index and the domain's main document. Update the roadmap only if the delivery horizon changed. Recorded benchmark rows and dated architecture decisions are historical records. Do not rewrite them to resemble the present.
