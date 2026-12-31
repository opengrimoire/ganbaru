# Application security boundaries

This document lists the trust boundaries between the webviews and the Rust host. Tauri webviews only present data and orchestrate requests. Rust owns database access, filesystem paths, native dialogs, imports, exports, process control, credentials, notifications, media hosts, application blocking, and other operating-system effects.

## Tauri capabilities

Capabilities grant only the plugin operations that a window or platform needs. No platform exposes generic filesystem or shell plugins to the webview. Desktop exposes scoped window, event, and zoom operations. Android exposes notification permission checks and the repository-owned mobile plugin commands.

Application commands are also ACL-checked: a webview can call only the commands its capability allows, and an unlisted command fails closed.

- `apps/client/src-tauri/permissions/app-commands.toml` defines two command sets: every registered command for the app-owned main and tab webviews, and a small Focus set for overlay and blocker windows.
- Desktop capabilities select webviews by label, never the main window, so Chat preview webviews attached to it get no command or plugin grant.
- Functions that only Rust calls, such as Chat browser tools for the internal MCP endpoint, are not registered as commands.

No webview can create windows or webviews. To detach a tab, the webview asks Rust, which accepts only a tab window of the app root with bounded parameters.

URL opening uses an allowlist of product destinations on both platforms, not arbitrary web addresses: the repository, releases, license, icon and sound attributions, and the Notion authorization guide on desktop. Feature-owned native commands, such as Notes hyperlink opening, check their own URLs and do not widen this allowlist.

The capability files in `apps/client/src-tauri/capabilities/` are authoritative for exact grants. Do not copy the permission list into documentation.

## Content security policy

The production CSP runs only bundled scripts and permits Tauri IPC plus the sources that current features need. These exceptions are scoped, not a generic permission for remote scripts or frames:

- Desktop permits `http://127.0.0.1:*` image and media sources for the Music loopback service, whose port and token change per launch.
- Chat previews are separate native webviews, not frames, so they need no CSP source.
- Every platform denies every frame source.
- Android also permits a connection to the GitHub releases API for its in-app update check.

The development CSP also supports Vite and hot reload, including `unsafe-eval`. Do not copy a development exception into production configuration.

On desktop, a navigation guard sends any app webview that loads a page outside the app origin back to the last app URL. On Linux and macOS the foreign page can commit briefly, but it gets no command grant, because capabilities match the app origin. The guard does not check frames, which the CSP governs. Chat preview webviews keep their own navigation policy. Android has no guard yet.

Inline styles are allowed for dynamic Svelte layout, theme, and calendar geometry. Inline scripts and object embedding stay prohibited unless a later feature gets a separate review.

## Native dialogs and document transfer

Rust owns file import and export. Desktop commands open native dialogs, apply limits, validate the selected path, and return bounded data or a narrow result. Import roots come only from the native picker inside the same command, never from a webview path. Rust rejects broad roots: the filesystem root, home, and the active vault. The webview never gets a reusable filesystem grant.

Music keeps paths in the webview, so Rust holds the authority instead:

- A Music picker records a grant in Rust when it returns a folder or file.
- Every desktop Music command that takes a path acts only on a path that a grant or a root binding on this device covers. Device-local app state keeps the grants.
- Artwork overrides are not paths. The picker copies the image into the vault and returns a managed reference.
- Coverage is lexical: Rust rejects `..` segments before any filesystem call. Symlinks inside a chosen folder keep working, because libraries on mounted shares often use them.
- Rust always rejects Windows device namespaces.
- Refusals never echo the path.

Android uses system document providers and MediaStore through repository-owned plugins. The native layer validates names, type, size, and operation mode. It exposes selected content or a bounded export result, not a generic content URI or storage API.

User cancellation is an ordinary typed outcome, not a path or permission error.

## Vault and configuration

Vault selection checks the folder before it changes the active pointer. The folder must be an absolute existing directory with a Ganbaru marker of the supported schema version and a valid id. A folder without a marker becomes a new vault only when it is empty. These checks run before anything is written into the folder. A later database open failure is reported without deleting or recreating the vault.

A vault database is untrusted input. Before a read-write open, a restore, a snapshot validation, or a guarded sync open, Rust compares its schema with the catalog that the applied migrations build. It rejects any extra, missing, or changed table, index, trigger, or view. Restore runs this check before the SQLite integrity check. Every connection disables `trusted_schema` and runs in SQLite defensive mode. Read-only opens skip the catalog comparison, because a replica can read a newer schema, and rely on query-only access.

Rust writes configuration through validated key-level patches, so independent windows cannot rewrite a whole store from stale frontend copies.

- A preference patch must name a key in the Rust preference registry and pass its value rule and size bound. A stored preference that fails its rule reads as the default.
- Only native Chat commands write the `chat` entry of the device preference file, as a validated typed structure.
- Distraction rules are SQLite rows that only fine-grained native commands change. The desktop publishes the assembled rules to the browser host as a bounded device-local file, which the host ignores unless it names the active vault.
- Configuration readers have size limits, and Rust refuses a write that would exceed them, so a saved configuration always reads back.

A vault can come from someone else, so its contents must not redirect app writes:

- Vault files, managed assets, and exports are written through `ganbaru-atomic-files`. It creates an exclusive temporary file next to the target and renames it over the target, so a planted symlink is replaced, not followed.
- Managed asset writes create their folders one level at a time below the vault root and refuse a symlinked folder on the way.
- Opening or selecting a vault refuses it when a fixed entry (`vault.json`, `vault.lock`, the database files, `assets/`, or `projects/`) is a symlink.
- It also refuses a vault id outside a safe character set or length, because the id names key store accounts and key files.
- The vault root itself can be a link that the user made.

File permissions on Unix:

- App state, the vault marker, and the database files are owner-only. Rust tightens an existing database when it opens for writing.
- Vault folders that Ganbaru creates, staging folders, and database rollback copies are owner-only.
- A vault folder that the user picked keeps its permissions, and a vault on a file system without Unix permissions still opens.
- Assets and exports keep the default permissions, so other tools can read them.
- The desktop app config directory is owner-only. It holds device identity, usage spools, and runtime snapshots.

The active vault path is configuration, not a hardcoded Documents location. Managed child paths are derived below the validated active root.

Rust fixes which database each process serves when the frontend first asks: the vault, or on desktop the isolated benchmark database during a pending benchmark relaunch. The choice holds until the process exits. Rust checks every command against it, so a webview cannot switch databases or reach the other one. Rust-owned runtimes always open the vault, and benchmark fixture commands write only the benchmark database of a benchmark process.

## Managed assets

Profile images, project images, Chat attachments, Notes assets, and browser artifacts live in feature-owned managed locations. Before it copies a file, import validates the source type, size, content signature, path identity, and symlink status. Media and PDF types come from container signatures, not only extensions. Files that the user chose in a native picker can be links. Import references and managed vault files are read only when the final path component is not a link.

Rust stores a managed relative path only after normalization, so an arbitrary external path never becomes a managed asset. Cleanup rechecks live references before deletion. A webview can request deletion only of files that the user is replacing. Rust deletes a project image only when this process wrote it and the vault database no longer mentions it, and it never deletes the saved profile image.

Errors do not echo absolute source paths without need.

### Quick note images and recordings

Quick note images and recordings are content-addressed: a file name is the SHA-256 of its bytes plus the extension of its detected type, and every read verifies the bytes against the name.

- A device accepts only files that pass their class check, so a forged or damaged file cannot pass as one that a note references.
- A device writes a file from another device only after its bytes match the digest, type, and size of a reference. [Managed assets in exchange](../sync/exchange.md#managed-assets-in-exchange) owns the transfer checks.
- The coordinator accepts uploads only from authenticated enrolled devices, with one bounded pending upload per device, and applies the same verification.
- An enrolled device can therefore add, at most, verified but unreferenced files, which cleanup removes.

A daily cleanup deletes only content-addressed files that no live row, open conflict, or recovery entry references, and that no transfer touched for a day. A file imported for an unsaved draft therefore survives until the draft is saved.

On Linux, a desktop command reads pasted images from the system clipboard, because WebKitGTK leaves them out of paste events. It reads only images, within the Quick note image limits. Dropped files are imported from the paths that the operating system delivered, never from webview paths. Both go through the same validation.

A recording must be a WebM, Ogg, or MP4 audio container of the type that its reference names, within 24 MiB. Audio is captured only while the recorder or the [dictation](../../features/dictation.md) control shows it.

- On Windows and Android, recording uses the microphone in the app webview, under the platform permission prompt.
- On Linux, webviews keep WebKitGTK's refusal of media capture, and the Rust host records through GStreamer. The app webview can start a capture and finish or cancel only the capture that it started. The host stores the result through the same recording import checks.

Image bytes display through `blob:` URLs, which the image CSP permits.

## Notes content and history

Notes rich content, formulas, imports, transfer manifests, comments, and asset references are untrusted structured input. Before any change, Rust validates types, sizes, nesting, IDs, graph relationships, and path boundaries.

Rust validates compressed history before it parses it, including its decompressed size and content digest. Loading a project version stops at a fixed memory budget, so a stored manifest cannot expand into unbounded memory. Restore applies canonical writes in a transaction and rebuilds disposable indexes after success.

Markdown and HTML renderers sanitize or avoid active content. Export never runs embedded scripts or resolves arbitrary local paths. Chat Markdown escapes raw HTML before sanitization. Readers of untrusted JSON keep keys such as `__proto__` as data and never change an object's prototype.

## Calendar and import parsers

iCalendar import bounds file size, component and property counts, nesting, text expansion, recurrence expansion, and preserved source data. Import can keep unknown properties as bounded data, but never interprets them as application commands.

Recurrence expansion has a hard occurrence guard and a requested date window. A malformed or unsupported rule returns a controlled result and does not consume unbounded CPU or memory.

Notification payloads and platform callbacks are untrusted. They identify a bounded application action, and Rust repeats authorization and current-state validation before any change. Desktop notification text is bounded plain text, escaped where the server reads markup, so vault text never renders as links, images, or formatting. Only a fixed number of notifications wait for an action at once; past that limit, notifications still show, but without action buttons.

## Pomodoro overlays and enforcement

Desktop Pomodoro blockers and overlays are native windows, controlled by Rust and by narrowly scoped frontend events. They expose no general click-capture or arbitrary window-creation API. Enforcement follows canonical Pomodoro transitions, so a stale window event cannot resume, stop, or change a newer run.

Browser and desktop anti-distraction enforcement get only the rule and focus state that their surface needs. The Chrome native-messaging host validates message shape, size, and the allowed command set; it is not a generic shell bridge. It never opens the vault database and reads only the device identity and the vault marker. It writes usage samples and block events to the device-local spool, and the app validates them before it moves them into the vault.

Mobile enforcement plugins expose only launchable-app discovery, selected settings intents, foreground checks, and durable usage operations. Accessibility or usage-access grants do not authorize unrelated data collection.

## Music loopback service

Desktop Music uses an ephemeral loopback service for selected local media. Android does not start it. Being local does not make the origin trusted.

- The service binds to 127.0.0.1 on an ephemeral port. It answers only requests whose `Host` is exactly that address and port, which refuses DNS rebinding.
- Per-process random tokens protect the routes. The service never logs, persists, or returns them in errors.
- Media responses send no CORS headers.

The server accepts a small bounded HTTP subset. Authorized media streams have their own connection budget, so a local process without the media token cannot starve playback. Responses disable caching and MIME sniffing and apply a CSP that denies active content.

## Music tab endpoint

Desktop Music controls the [music tabs](../../features/distractions/browser.md#music-tabs) through a second loopback listener. The native messaging host connects to it and relays messages between the app and the extension.

- The listener opens only when Music needs YouTube or Spotify. It binds to 127.0.0.1 on an ephemeral port and closes when the app exits.
- The app writes the port and a random token for this launch to a file that only the current user can read. The host refuses a file of another user.
- The host proves access with the token in its first message. The token never reaches the extension or a page.
- One browser owns playback. A second one is refused while the first is connected.
- Every message has a closed type, a protocol version at the start of the connection, and a size limit. The extension and the app both validate it.
- Messages carry only playback commands, playback state, and playlist entries. They cannot reach the vault, files, or other commands.

## Dictation helper

Speech recognition runs a third-party recognizer over audio of the microphone or of a stored recording. The recognizer has its own unsafe code, so on desktop it stays out of the app process.

- The app starts one `ganbaru-dictation` process for each dictation and ends it with the dictation. On Linux and macOS it starts with an empty environment.
- The app sends audio through standard input and reads recognized words from standard output. Both directions have a closed message format with size limits.
- On Linux the helper confines itself with Landlock and seccomp before it reads any audio. It keeps read access to its model folders and has no network, no other files, and no write access. An older kernel cannot confine it. Dictation still works there, and the app logs it.
- On Windows the helper is a separate process without a sandbox.
- Android cannot ship a second program, so the recognizer runs on a thread of the app there.
- Audio and text never leave the device, and the helper stores nothing.

Builds bundle the models and check them against pinned digests ([Vendored source and models](supply-chain.md#vendored-source-and-models)).

The app, not the helper, downloads the models of the other languages that the user enables. It gets each file over TLS from Hugging Face, at a fixed revision, and sends nothing about the user or the vault. A file reaches the model folder only when its size and digest match the ones in the source.

## Dictation into other apps

Only the user starts a dictation into another app, with the [shortcut for any app](../../features/dictation.md#shortcut-for-any-app).

- It uses the text before the caret only to choose spaces and capital letters. That text stays in memory for the dictation.
- It writes nothing into a field that its app marks as a password. On Linux this includes a PIN.

On Linux, the dictation makes Ganbaru the IBus input method of the session. An input method sees every key press and the text around the caret, so these rules apply:

- Ganbaru is the input method only while that dictation runs. It gives the previous input method back when the dictation ends or the app exits.
- It looks at keys only for Escape and for whether a key arrived. It passes every other key to the app and neither keeps nor logs any.
- The shortcut starts the installed app with `--dictate`. That process can only tell the running app that the user pressed the shortcut, and carries no other data.

On Windows, Ganbaru asks UI Automation for the focused field and types with `SendInput`:

- It sees no key presses. Windows only reports the registered shortcut, and Escape while a dictation runs. Before it types, Ganbaru only asks whether Ctrl, Alt, or the Windows key is down.
- It asks a field first whether it is a password. It reads nothing else from a password field, or from a field that does not answer.
- It looks at the focus again right before each write. Another app can still take the focus between that check and the characters.
- The window that shows the dictation has its own capability. That window can only listen to events and cannot call a command.

## Privileged Linux helpers

Linux packages install two root-run helpers under `/usr/lib/ganbaru/`: `ganbaru-sync-firewall` for LAN sync firewall rules (see [Linux firewall authorization](../sync/enrollment.md#linux-firewall-authorization)) and `ganbaru-package-update` for in-app package updates.

- Each helper is a separate binary with no GUI library. Its own PolicyKit action names it with its fixed first argument.
- The policy asks for the administrator password on every run and never keeps an authorization.
- The app runs a helper only through `/usr/bin/pkexec`, with fixed paths and no shell.
- The app runs a helper only when the app is the packaged `/usr/bin/ganbaru` and the helper is a root-owned file in a root-owned folder.

The package update helper takes only the name of apt, dnf, or zypper and checks that the manager lists the installed `ganbaru` package. It runs fixed non-interactive commands from root-owned system paths with a cleared environment. It never installs a missing package, imports keys, or accepts other arguments. The AUR package ships no package update helper.

## URL and network adapters

Each network-capable feature uses its own adapter and allowlist. Do not add a shared open-any-URL or fetch-any-host command. An adapter that can reach user-controlled destinations handles redirects, DNS resolution, IP literals, loopback, link-local and private ranges, credential-bearing URLs, and response-size limits. [Network and privacy](network-and-privacy.md) lists the current flows.

## Blocking native work

Filesystem, process, media, Git, and operating-system work that can block runs outside the async database executor. While it waits, it never holds a SQL transaction or shared async mutex. Cancellation, output, time, and concurrency are bounded. Git and hosted CLI runs stop their whole process tree on timeout or cancellation. See [Native backend](../../architecture/native-backend.md#asynchronous-and-blocking-work).
