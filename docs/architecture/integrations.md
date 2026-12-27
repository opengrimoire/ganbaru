# Integration boundaries

Ganbaru integrates with local tools and operating-system services and stays useful offline. Every integration is optional and capability-scoped. No integration overrides canonical application authority.

## Native coding-agent providers

Desktop Chat supports Rust-owned native transports for Anthropic, OpenAI, Google, xAI, GitHub, OpenCode, Kiro, Meta, and Pi. Ganbaru keeps provider-native interaction concepts and normalizes durable events and organizational history.

Provider sessions never own channels, agent identity, project commitments, or access policy. Each organizational run resolves one execution target and one immutable authorization revision before dispatch. An adapter enforces provider-specific safety only where it can verify it.

See [AI integration](../features/ai/README.md), [Chat](../features/chat/README.md), and [Chat access control](../data/access-control.md).

## Internal host tools and external MCP

An active native Chat run can receive an ephemeral loopback MCP endpoint for narrowly scoped host tools that Ganbaru owns. This endpoint is application infrastructure. It is not a general local API and not a participant identity.

A separately authorized MCP service for external clients is planned. It must not accept possession of the internal endpoint or provider-native trust as authorization.

## Browser extension

The Chromium Manifest V3 extension talks to a separate local native messaging host. The extension receives bounded blocker state, reports redacted events, and opens a block page that it owns. The host never opens the vault. It writes redacted block events and usage to a device-local spool, and the app ingests that spool. The same host also relays the bounded [music tab messages](../features/distractions/browser.md#music-tabs) between the extension and the running app. The extension never turns the browser into a general data bridge.

Firefox support is planned with the same product-level rule semantics. See [Distraction blocker](../features/distractions/README.md).

## Media

- Desktop local audio uses the Rust media service with Rodio and selected Symphonia decoders.
- Local video uses the platform WebView media stack through a token-gated loopback file host.
- Android local audio uses a Media3 session service and selected document-tree grants.
- YouTube and Spotify on desktop play in tabs of the user's browser, through the Chromium extension. The extension uses the normal controls of each page and never changes its ads.

Ganbaru uses no embedded YouTube player, because the [YouTube Required Minimum Functionality](https://developers.google.com/youtube/terms/required-minimum-functionality) rules do not allow the presentation that Ganbaru wants. Ganbaru uses no Spotify Web API, because its access rules exclude a local app that anyone can build and run. Ganbaru never extracts or proxies streams. Controlling a tab from an extension is not an official interface of either service, so the risk of a page or policy change stays. That risk is higher for Spotify, whose [user guidelines](https://www.spotify.com/legal/user-guidelines/) restrict automated reading. For this reason, Ganbaru reads a Spotify page only when the user adds or refreshes that link, and one page at a time.

Music files stay where the user keeps them. The vault stores library metadata, playlist definitions, assignments, and playback state. See [Music](../features/music/README.md).

## Android services

Android adapters cover document selection and portable backup, Calendar and Pomodoro notifications, background local audio, selected-app usage awareness, and explicitly consented blocking. They use operating-system settings and permissions. They never translate desktop authority into mobile commands.

Device-local schedules, journals, and selected-document references reconcile into canonical vault records. They never become independent sources of truth. See [Android](../platforms/android/README.md).

## Network defaults

Normal productivity features work without network access. Each network use is feature-specific and visible. Examples include:

- An explicitly requested remote Notes import.
- YouTube and Spotify playback.
- Update checks for the app and for configured provider CLIs.
- The list of ACP agents, when the person opens its picker.
- A configured provider.

Automatic update notifications are a device preference, so an enrolled device cannot turn them off for another device.

Loopback servers use random bearer tokens, bounded requests, narrow registries, and process-lifetime scope. A loopback address alone is not authentication.

## Sync and collaboration

Adding devices over a private LAN is implemented between the desktop and Android devices of one person. It uses a pinned, paired transport and gives a newly enrolled device one validated complete vault copy. After that, it carries concurrent sync operations between the devices.

- Typed domain operations replicate most domains concurrently between enrolled devices.
- An optional user-hosted Rust relay for encrypted records is implemented in source.
- Character-level text merging is deferred. Notes block text replicates as a surfaced register, between people as between devices.
- Sharing with other people uses the same transport through shared spaces. See [Contacts and invitations](../features/collaboration/README.md).

Every transport must preserve local canonical storage. Every transport must enforce resource visibility for derived data as well as for direct reads. See [Sync and collaboration](../data/sync.md).

## Planned BYOK assistants

A general BYOK assistant path is planned for hosted and local models. It will use typed Ganbaru operations and explicit data scopes. It will not inherit arbitrary shell or filesystem authority from native coding-agent Chat.
