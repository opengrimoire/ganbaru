# Distraction rules and activation

Phase rules block websites and apps during Pomodoro phases. This document covers activation, rule modes, matching, and built-in categories.

## Current activation

Browser, desktop, and Android phase rules are global active-vault configuration. They can apply during focus, short break, or long break, and can pause while the user manually pauses a focus session. The native Focus owner publishes a short-lived phase snapshot to adapters that enforce while the main UI is absent. A phase that ended and waits for the user keeps its rules until the user continues, the session stops, or the event ends. A finished break thus does not open blocked sites and apps by itself.

Usage limits are a separate activation source and stay active outside Pomodoro phases.

## Planned activation

Work environments may later provide context-specific overrides and manual activation. A morning routine may later activate rules after a sleep-alarm flow. Neither is current rule ownership. Environment overrides should reuse the same deterministic matcher and keep current global configuration as an explicit fallback. They cannot silently migrate canonical rule storage or grant broader native authority.

## Rule modes

**Blacklist mode** allows by default and blocks selected hosts or category presets, with explicit exceptions.

**Whitelist mode** blocks ordinary browsing during an active phase and allows selected task resources and safety surfaces.

Desktop and Android app enforcement is blocklist-only. Absence from the block targets, plus mandatory protected-app rules, acts as the app allowlist.

### Android rule bounds

Guardian enforces a bounded number of rules and usage limits. One bad rule or oversized limit never stops the valid rules from publishing.

- An Android rule's identity must be a valid package name. Sync admission refuses a synced rule that is not.
- Publication skips, with a diagnostic, any stored rule Guardian cannot enforce, such as an invalid package or a rule past the count bound. Enabled rules rank first for that bound. Adding an Android rule is refused once the vault holds as many rules as Guardian enforces.
- Usage limits publish the same way: invalid packages are skipped, each limit keeps its first packages up to the per-limit bound, and enabled limits rank first for the limit count. A limit that would push the published rules past their byte budget is left out, and smaller limits after it still publish.
- Settings refuses a limit edit that adds an Android package past the per-limit bound, or that gives a limit its first packages once as many limits with packages exist as Guardian publishes. A synced limit already over a bound stays editable and removable while it gains no package.
- Published rule and limit names lose leading and trailing whitespace and control characters, and are cut to Guardian's display bound. When nothing remains, Guardian shows the package name or the limit identity.

## Browser rule kinds

Implemented browser rules cover normalized hosts, built-in categories, custom category stacks, explicit blocked hosts, explicit allowed hosts, and exceptions. Planned richer rules may target paths, videos, playlists, channels, creators, or locally extracted task metadata.

User-authored URL patterns use a bounded application grammar, not arbitrary regular expressions. Query-string matching is off by default, because queries can contain searches, document identifiers, tokens, and personal data.

## Deterministic precedence

The target matcher resolves conflicts in this order:

1. Emergency and browser safety allowlist.
2. Explicit session allow.
3. Explicit event allow.
4. Explicit event block.
5. Explicit future environment allow.
6. Explicit future environment block.
7. Category allow.
8. Category block.
9. Default policy for the selected mode.

Within one level, the most specific path or host rule should win. This is target behavior: the current matcher takes the first matching rule. User-authored rules win ties against built-in presets. Any recency tie-breaker must use durable rule ordering and show in the explanation.

Session, event, and environment levels are planned. The current matcher applies the safety allowlist first. In blacklist mode it then applies explicit exceptions, explicit blocked hosts, custom category stacks, and built-in categories. In whitelist mode it then applies allowed hosts. Future levels must slot in without changing the relative order of these.

## URL normalization

Matching canonicalizes scheme and host, removes default ports, normalizes internationalized hosts, removes fragments, and excludes query strings by default. A host rule includes its documented subdomain behavior. Path rules stay explicit and bounded.

The native command that saves a rule reads what the person typed, and returns the rule as stored. Forms show that answer and keep no rule logic of their own.

## Pomodoro lifecycle

- Entering a configured phase publishes fresh enforcement state.
- Moving to a disallowed phase clears or changes the applicable rule snapshot.
- A manual focus pause can suspend enforcement when configured. Idle and suspend pauses keep enforcing, because the user did not choose them.
- Resume requires fresh state and never revives an expired snapshot.
- Stopping a run, ending an event, switching vaults, clean app exit, and factory reset clear current phase enforcement.
- Short expiration handles abrupt process death, so stale rules fail open.
- A malformed phase snapshot authorizes nothing: it enforces no phase rules and allows no desktop closes.
- A failed usage read, or a usage limit configuration that fails to parse, never suspends phase enforcement.

## Content-aware rules

Content-aware matching is planned. The progression is:

1. Deterministic URL, path, video, playlist, and channel identities.
2. Minimal local metadata on explicitly supported sites.
3. Optional AI relevance only when the user selects a provider and approves the context and redaction policy.

The extension never sends complete page text directly to a remote model. Deterministic rules stay the fallback when metadata or AI is unavailable.

## Default categories

Built-in presets may cover social media, streaming, news, sports, adult content, gambling, gaming, shopping, dating, and trading. News stays disabled by default, because it often overlaps legitimate research.

Presets are maintained rule bundles, not a browsing catalog. Users can disable a broad preset and create a precise custom stack when it causes false positives.

A preset matches listed sites, and keywords in the host or subreddit name. Avoiding a false positive on a common site is more important than catching every distracting site. A keyword must therefore be unlikely inside ordinary words, or the preset must list exceptions for known harmless matches, such as `cryptography` for the `crypto` keyword. NSFW subreddit keywords are broad on purpose, because Reddit itself is a distraction during Focus.

### App categories

The same categories cover phone and computer apps. Each category has one toggle for websites and one for apps, because a user can want only one of them. The app toggles start with the same defaults as the website toggles. A custom category has one toggle for its websites and its apps.

- **Phone apps** match by package name, because it is unique and does not change with the language. Only the keywords also look at the display name.
- **Computer apps** match by the names and process names of the installed application catalog.
- **Games of a store** match by the folder that their program runs from. See [store games](native-apps.md#store-games).
- A shipped catalog lists the common packages, including popular ones from outside Google Play. It also lists the package prefixes of known publishers, and keywords with exceptions for known harmless matches. Keywords never match system apps.
- Android declares which apps are games, and so do Linux desktop entries. The gaming category uses this declaration for every game that the catalog does not list, so the catalog does not have to name every game.
- An app belongs to one built-in category. The most specific match wins: package, publisher prefix, keyword, then the declaration of the system.
- Messaging apps belong to no category, because people need them to reach each other.
- An app exception keeps one app available while its category is blocked. Turning off the separate rule of an app is not an exception.

Only installed apps are classified. The phone therefore enforces a short exact list, and the size of the catalog does not affect its battery or memory. A game that only its Linux desktop entry declares is known on that computer alone. The time of a store game counts on every device.
