# Application security boundaries

This document lists the trust boundaries between the webviews and the Rust host. Tauri webviews only present data and orchestrate requests. Rust owns database access, filesystem paths, native dialogs, imports, exports, process control, credentials, notifications, media hosts, application blocking, and other operating-system effects.

## Tauri capabilities

Capabilities grant only the plugin operations that a window or platform needs. No platform exposes generic filesystem or shell plugins to the webview. Desktop exposes scoped window, event, and zoom operations. Android exposes notification permission checks and the repository-owned mobile plugin commands.

Application commands are also ACL-checked: a webview can call only the commands its capability allows, and an unlisted command fails closed.

- `apps/client/src-tauri/permissions/app-commands.toml` defines two command sets: every registered command for the app-owned main and tab webviews, and a small Focus set for overlay and blocker windows.
- Desktop capabilities select webviews by label, never the main window, so Chat preview webviews attached to it get no command or plugin grant.
- Functions that only Rust calls, such as Chat browser tools for the internal MCP endpoint, are not registered as commands.
- Runtime tests keep the permission file equal to the registered handlers, and a frontend test keeps the Focus set equal to what overlay code can reach.

No webview can create windows or webviews. To detach a tab, the webview asks Rust to open a tab window. Rust accepts only a `view-` label, the app root with the tab query, a bounded position, and an opaque background color.

URL opening uses an allowlist of product destinations on both platforms, not arbitrary web addresses: the repository, releases, license, icon and sound attributions, and the Notion authorization guide on desktop. Feature-owned native commands, such as Notes hyperlink opening, parse and check their own URLs before delegation and do not widen this allowlist.

The capability files in `apps/client/src-tauri/capabilities/` are authoritative for exact grants. Do not copy the permission list into documentation.

## Content security policy

The production CSP runs only bundled scripts and permits Tauri IPC plus the sources that current features need. These exceptions are scoped, not a generic permission for remote scripts or frames:

- Desktop permits `http://127.0.0.1:*` image, media, and frame sources for the Music loopback service, whose port and required page token change per launch.
- Desktop permits `https://www.youtube-nocookie.com` frames for YouTube source previews in the Music builder.
- YouTube player scripts run only inside the loopback host page, under that page's own policy.
- Chat previews are separate native webviews, not frames, so they need no CSP source.
- Android denies every frame source and hosts YouTube in a separate bridgeless native WebView (see [Android permissions and security](../../platforms/android/permissions-and-security.md#webview-and-bridge)).
- Android also permits a connection to the GitHub releases API for its in-app update check.

The development CSP also supports Vite and hot reload, including `unsafe-eval`. On Android the Tauri CLI chooses the dev server address at launch, so the development policy accepts any host, but only on the fixed dev server and hot reload ports. Image and media sources stay as open as in production. Do not copy a development exception into production configuration.

On desktop, app webviews stay on the app document. A navigation guard catches every main-frame page load outside the Tauri app origin. In development builds, the guard also allows the dev server.

- The guard sends the webview back to the last app URL that it showed.
- On Windows, navigation requests report only the main frame, and the guard refuses the navigation before it starts.
- On Linux and macOS, the foreign page can commit briefly before recovery. It gets no command grant, because capabilities match the app origin.
- The guard does not check frames; the CSP frame sources above govern them.
- Chat preview webviews keep their own navigation policy.
- Default webview behavior already refuses new windows.
- Android has no guard yet.

Inline styles are allowed for dynamic Svelte layout, theme, and calendar geometry. Inline scripts and object embedding stay prohibited unless a later feature gets a separate review.

## Native dialogs and document transfer

Rust owns file import and export. Desktop commands open native dialogs, apply extension and size limits, validate the selected path, and return bounded parsed data or a narrow result. Import roots, such as a Notion export folder, come only from the native picker inside the same command, never from a webview path. Rust rejects broad roots: the filesystem root, home, and the active vault. The webview never gets a reusable filesystem grant.

Music keeps paths in the webview, so Rust holds the authority instead:

- A Music picker records a grant in Rust when it returns a folder or file. A typed or pasted local file needs one native confirmation.
- Every desktop Music command that takes a path acts only on a path that a grant or a root binding on this device covers. These commands are artwork, embedded artwork, media hosting, probing, reveal, root binding, relink, item repair, and background audio.
- Artwork overrides are not paths. The picker copies the image into the vault and returns a managed reference, which Rust parses and checks against the stored file before it reads or hosts it, so no grant is recorded.
- Refresh scans the folder bound natively for the root, whatever the request names.
- Coverage is lexical: Rust rejects `..` segments before any filesystem call. Symlinks that the user placed inside a chosen folder keep working, because libraries on mounted shares often use them.
- Rust always rejects Windows device namespaces. Network shares are reachable only through a picker grant or a root binding.
- Device-local app state keeps the grants, with a cap that evicts the oldest first, so restored sessions and background audio keep playing after a restart.
- Background audio checks the file type with `stat` before it opens the file. Its commands run off the main thread, with a bounded wait for the audio engine.
- Refusals never echo the path.

Android uses system document providers and MediaStore through repository-owned plugins. The native layer validates display names, MIME ambiguity, size, UTF-8 where required, and operation mode. It exposes selected content or a bounded export result, not a generic content URI or storage API.

User cancellation is an ordinary typed outcome, not a path or permission error.

## Vault and configuration

Vault selection checks the folder before it changes the active pointer. The folder must be an absolute existing directory with no symlinked fixed entries, and must hold a Ganbaru marker with the supported schema version and a valid id. A folder without a marker becomes a new vault only when it is empty. These checks run before anything is written into the folder. The database opens after selection, and a failure there is reported without deleting or recreating the vault.

A vault database is untrusted input. Read-write opens (selection, import, and startup), restore and snapshot validation, and the guarded sync open first compare its `sqlite_schema` with the catalog that the same applied migrations build in an empty database. The comparison rejects any extra, missing, or changed table, index, trigger, or view, including FTS5 shadow tables and a migration history that is not a table.

- For the complete embedded chain, the catalog comes from a committed snapshot. The snapshot is used only when its recorded migration versions and checksums equal the embedded ones. A test requires it to equal the catalog that the real chain builds.
- Older histories build their catalog by running the chain.
- Restore runs this check before the SQLite integrity check, so integrity checking never reaches virtual tables that the file reshaped.
- Every connection disables `trusted_schema`, enables `cell_size_check`, and runs in SQLite defensive mode.
- Read-only opens skip the catalog comparison, because a replica can read a newer schema. They rely on query-only access and those connection settings.

Rust writes configuration through validated key-level patches, so independent windows cannot rewrite a whole store from stale frontend copies.

- A preference patch must name a key in the Rust preference registry and pass its value rule and size bound. A stored preference that fails its rule reads as the default.
- Only native Chat commands write the `chat` entry of the device preference file. They parse and validate it as a typed structure, and Rust refuses generic patches into it.
- Chat behavior is `chat.behavior.*` preferences under the same registry rules, portable apart from the device-scoped multiline terminal paste confirmation.
- Distraction rules are SQLite rows that only fine-grained native commands change, each validating its edit. The desktop owner publishes the assembled rules to the browser host as a device-local file. The host reads it with a 4 MiB bound and ignores it unless it names the active vault.
- Readers of the device preference file stop at 4 MiB, and readers of `vault.json` stop at 64 KiB. Rust refuses a device preference write that would exceed the read limit, so a saved configuration always reads back.

A vault can come from someone else, so its contents must not redirect app writes:

- Vault files, managed assets, and Notes, calendar, and theme exports are written through `ganbaru-atomic-files`. It creates a randomly named temporary file exclusively next to the target, syncs it, and renames it over the target. Exclusive creation refuses any existing entry, a symlink included, so a planted link at the temporary or final name is replaced, not followed.
- Managed asset writes create their folders one level at a time below the vault root and refuse a symlinked folder on the way.
- Opening or selecting a vault refuses it when `vault.json`, `vault.lock`, the database or its SQLite companion files, `assets/`, or `projects/` is a symlink.
- It also refuses a vault id outside the LAN sync wire alphabet (ASCII letters, digits, `-`, `_`, and `.`) or longer than 160 bytes, because the id names key store accounts and key files.
- The vault root itself can be a link that the user made.

File permissions on Unix:

- App state, the vault marker, and the database with its SQLite companion files are owner-only. Rust tightens an existing database when it opens for writing.
- Vault folders that Ganbaru creates, restore and snapshot staging, and database rollback copies are owner-only directories.
- A vault folder that the user picked keeps its permissions, and a vault on a file system without Unix permissions still opens.
- Assets and exports keep the default permissions, so other tools can read them.
- At startup, the app keeps the desktop app config directory owner-only. It holds device identity, usage spools, and runtime snapshots. The browser host creates any missing directory the same way.

The active vault path is configuration, not a hardcoded Documents location. Managed child paths are derived below the validated active root.

Rust fixes which database each process serves when the frontend first asks: the vault, or on desktop the isolated benchmark database. Rust selects the benchmark database only when the persisted benchmark state names a pending benchmark relaunch. The choice holds until the process exits. Rust checks the database that a command names against the choice, so a webview cannot switch databases mid-session or reach the other one. Rust-owned runtimes always open the vault. Benchmark fixture commands write only the benchmark database of a benchmark process. Rust reads and writes the benchmark state file within a 16 MiB limit.

## Managed assets

Profile images, project images, Chat attachments, Notes assets, and browser artifacts live in feature-owned managed locations. Before it copies a file, import validates the source type, size, content signature where applicable, path identity, and symlink status.

- Image, PDF, audio, and video types come from container signatures, not only extensions.
- A Notes file block records a media or PDF kind only when the signature matches the extension.
- Text attachments must be valid bounded text.
- A read opens the source once and checks its type and size through that handle.
- Files that the user chose in a native picker can be links. Import references and managed vault files are read only when the final path component is not a link.

Rust stores a managed relative path only after normalization, so an arbitrary external path never becomes a managed asset. Cleanup rechecks live references before deletion and records retry state when immediate removal is unsafe. A webview can request deletion only of files that the user is replacing:

- Rust deletes a project image only when this process wrote it and no text column in the vault database mentions it.
- The profile image command refuses the image that the saved configuration names.

Errors do not echo absolute source paths without need.

### Quick note images and recordings

Quick note images are content-addressed: a file name is the SHA-256 of its bytes plus the extension of its detected type, and every read verifies the bytes against the name.

- Every device writes the directories of the replicated asset classes. Writes take the managed write permit, so a vault replacement fences them.
- A device accepts only images that pass their class check, so a forged or damaged file cannot pass as an image that a note references.
- A device writes an image from another device only after its bytes match the digest, type, and size of a reference. [Sync](../sync.md) owns the transfer checks.
- The coordinator accepts uploads only from authenticated enrolled devices. It keeps at most one pending upload per device, as a temporary file beside its target, and removes it after five idle minutes or a refused chunk. It renames a file into place only after the same verification.
- An enrolled device can therefore add, at most, verified but unreferenced files, which cleanup removes after the grace period.

Cleanup is one daily sweep over every registered asset class. It deletes only content-addressed regular files that match all of these conditions, so a file imported for an unsaved draft survives until the draft is saved:

- No live row, open conflict, or recovery entry references the file.
- No transfer touched the file within a day. An answer to a peer's presence query touches nothing.
- The file is older than a day.

On Linux, WebKitGTK leaves copied images out of paste events. When a paste carries no text, the editor asks a desktop command to read the image on the system clipboard. The command reads only images, refuses sizes past the Quick note image limits before it converts or imports them, and imports through the same validation into the active vault. Dropped files are imported the same way, from the paths that the operating system delivered with the drop, never from webview paths.

Quick note recordings use the same content-addressed storage, verification, sync checks, and cleanup as images. A recording must be a WebM, Ogg, or MP4 audio container of the type that its reference names, within 24 MiB.

- On Windows and Android, recording uses the microphone in the app webview. Windows keeps the WebView2 prompt. Android admits the microphone permission as its platform permissions describe.
- On Linux, webviews keep WebKitGTK's default refusal of media capture, and the Rust host records through GStreamer instead. The app webview can list the audio sources, start a capture of one, and finish or cancel only the capture that it started.
- The host keeps one capture at a time, bounds its bytes, and stores the result through the same recording import checks.
- Audio is captured only while the recorder shows that it is recording.

Image bytes cross IPC as raw request and response bodies, not data URLs, and the webview shows them through `blob:` URLs, which the image CSP permits. Android cannot send raw request bodies, so its imports carry bounded base64 text that Rust size-checks before decoding.

## Notes content and history

Notes rich content, formulas, imports, transfer manifests, comments, and asset references are untrusted structured input. Before any change, Rust validates types, sizes, nesting, IDs, graph relationships, and path boundaries.

Rust validates compressed history before it parses it: encoding, declared and actual decompressed size, content digest, and JSON shape. Chunked history also has per-chunk and reconstructed-size limits. Loading a project version refuses a manifest that lists a row twice in one table, and stops before the decoded rows exceed a 1 GB budget. A stored manifest therefore cannot expand many small compressed bundles into unbounded memory. Restore applies canonical writes in a transaction and rebuilds disposable indexes after success.

Markdown and HTML renderers sanitize or avoid active content. Export never runs embedded scripts or resolves arbitrary local paths. Chat Markdown escapes raw HTML before sanitization, and the sanitizer allows no `data-*` attribute except the renderer's own link marker. Readers of untrusted JSON keep keys such as `__proto__` as data and never change an object's prototype.

## Calendar and import parsers

iCalendar import bounds file size, component and property counts, nesting, text expansion, recurrence expansion, and preserved source data. Import can keep unknown properties as bounded data, but never interprets them as application commands.

Recurrence expansion has a hard occurrence guard and a requested date window. A malformed or unsupported rule returns a controlled result and does not consume unbounded CPU or memory.

Notification payloads and platform callbacks are untrusted. They identify a bounded application action, and Rust repeats authorization and current-state validation before any change.

- One builder sets all desktop notification text, with bounds.
- Summaries are plain text, as the freedesktop specification defines them, and bodies are markup-escaped on freedesktop servers. Vault or localized text therefore never renders as links, images, or formatting.
- Only a fixed number of notifications listen for an action at once, each for a bounded time. Past that limit, notifications still show, but without action buttons.

## Pomodoro overlays and enforcement

Desktop Pomodoro blockers and overlays are native windows, controlled by Rust and by narrowly scoped frontend events. They expose no general click-capture or arbitrary window-creation API. Enforcement follows canonical Pomodoro transitions, so a stale window event cannot resume, stop, or change a newer run.

Browser and desktop anti-distraction enforcement get only the rule and focus state that their surface needs. The Chrome native-messaging host validates message shape, size, and the allowed command set; it is not a generic shell bridge. It never opens the vault database and reads only the device identity and the vault marker. It writes usage samples and block events to the device-local spool, and the app validates them before it moves them into the vault.

Mobile enforcement plugins expose only launchable-app discovery, selected settings intents, foreground checks, and durable usage operations. Accessibility or usage-access grants do not authorize unrelated data collection.

## Music loopback service

Desktop Music uses an ephemeral loopback service for selected local media and the YouTube player. Android does not start it. Being local does not make the origin trusted.

- The service binds to 127.0.0.1 on an ephemeral port. It answers only requests whose `Host` is exactly that address and port, which refuses DNS rebinding.
- Per-process random tokens protect the routes. The service never logs, persists, or returns them in errors.
- The YouTube page token never authorizes media, because YouTube's player script runs inside that page and can read it. Media URLs carry their own token and per-launch keyed IDs that a path cannot predict.
- Media responses send no CORS headers.
- The page reports to the app with an exact `postMessage` target origin wherever the app origin can be named, and gives YouTube only its origin as the widget referrer.

The server accepts a small allowlisted HTTP subset, with bounded headers, deadlines, registrations, and resident artwork. Connections that still send headers share one bounded budget, and each holds it for at most the read deadline. Authorized media streams use a separate budget, so a local process without the media token cannot starve playback. Responses disable caching and MIME sniffing and apply a route-specific CSP: media and text routes deny active content, and YouTube routes permit only the origins that the embedded player requires.

Local media registrations use generation and retention rules, so a stale frontend load cannot remove the source of current playback.

## Privileged Linux helpers

Linux packages install two root-run helpers under `/usr/lib/ganbaru/`: `ganbaru-sync-firewall` for LAN sync firewall rules (see [Sync](../sync.md)) and `ganbaru-package-update` for in-app package updates.

- Each helper is a separate binary with no GUI library. Its own PolicyKit action names it with its fixed first argument.
- The policy asks for the administrator password on every run and never keeps an authorization.
- The app runs a helper only through `/usr/bin/pkexec`, with fixed paths and no shell.
- The app runs a helper only when the app is the packaged `/usr/bin/ganbaru` and the helper is a root-owned file in a root-owned folder.

The package update helper takes only the name of apt, dnf, or zypper and checks that the manager's database lists the installed `ganbaru` package. It runs fixed non-interactive commands from root-owned system paths with a cleared environment. It never installs a missing package, imports keys, or accepts other arguments. The AUR package ships no package update helper.

## URL and network adapters

Each network-capable feature uses its own adapter and allowlist. Do not add a shared open-any-URL or fetch-any-host command. An adapter that can reach user-controlled destinations handles redirects, DNS resolution, IP literals, loopback, link-local and private ranges, credential-bearing URLs, and response-size limits. [Network and privacy](network-and-privacy.md) lists the current flows.

## Blocking native work

Filesystem, process, media, Git, and operating-system work that can block runs outside the async database executor. While it waits, it never holds a SQL transaction or shared async mutex. Cancellation, output, time, and concurrency are bounded. Git and hosted CLI runs stop their whole process tree on timeout or cancellation. See [Native backend](../../architecture/native-backend.md#asynchronous-and-blocking-work).
