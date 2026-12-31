# Rewrite plan

**Status: Planned.** We will build a separate GPUI desktop app on the existing Rust crates and switch once it matches the current app. The Tauri app keeps shipping until then. The work starts with a prototype, because its results decide the scope and the timing.

## Principles

- **Same product:** the rewrite keeps the features, design, shortcuts, and themes. Redesigns are separate decisions.
- **Same data:** both apps use the same domain crates, migrations, and vault format.
- **One interface for each process:** the released app never mixes Svelte screens and GPUI screens.
- **Measured claims:** memory and speed statements come from the [performance records](../performance/README.md).

## Preparation in the current app

**Status: Implemented.** The application services do not depend on Tauri. The [native backend architecture](../architecture/native-backend.md#application-services) describes the result:

- `ganbaru-host` composes the services for any desktop shell. The current app and the headless tests use the same composition.
- The Tauri package keeps commands, windows, the tray, overlays, dialogs, the updater, the browser preview, and the Android bridges.
- A check fails when a crate outside the Tauri package starts to depend on Tauri.

Two rules stay valid until the rewrite starts:

- Put new services in Tauri-free crates, and put logic that does not draw anything in Rust when it must be authoritative.
- Keep feature behavior in specifications, so both interfaces follow one contract.

The prototype creates a `HostPlatform` with its own surfaces, calls `Host::new`, `recover`, and `start`, and then calls the services directly.

## Stage 1: prototype

Build a small desktop app that opens a development vault and shows the two hardest surfaces:

1. The Notes editor, with rich text, selection across blocks, and an input method.
2. A long Chat timeline, with streaming messages and code blocks.

Continue only when these conditions are true:

- Memory after launch and after repeated use is clearly lower than in the current app, with the same vault and method.
- Typing, selection, and scrolling feel at least as good on Linux and Windows.
- A screen reader can read and operate both surfaces.
- The browser preview has an acceptable solution on Wayland and Windows.

If a condition fails, the rewrite waits, and this document records the reason.

## Stage 2: application by feature

Start with the window, themes, localization, and shared controls. Then add one feature at a time. Use development vaults only, because the vault lock lets one Ganbaru process open a vault.

During this stage, a new desktop feature must be built twice. We intend to keep it a focused period with few new features.

## Stage 3: replacement

The GPUI app replaces the Tauri desktop app when:

- Every implemented desktop feature works, or a documented decision covers the difference.
- Manual acceptance passes on Linux and Windows.
- Existing users can update with their vault, preferences, and synced devices intact.

Then remove the desktop shell and the Svelte code that Android does not use.

## Why not a mixed app

We considered replacing one screen at a time inside the released app. We rejected it for these reasons:

- **Memory:** a mixed app needs the web engine and the GPUI graphics stack at the same time. We expect it to use more memory than the finished GPUI app, and more than the current app at the start. Later, it could use less than the current app if the screens that moved save more than GPUI adds. We have not measured this, and it is not the main reason.
- **State:** Calendar, Focus, Projects, Notes, and Chat are connected. Two interfaces must keep selection, drafts, themes, shortcuts, and drag in step.
- **Windows:** Tauri and GPUI each expect to run the event loop of the app. Web views inside GPUI also have [platform limits](gaps.md#browser-preview).
- **Processes:** two processes avoid the event loop problem, but one of them must then do all data access for the other.

All of that bridge code would be deleted at the end.

## Open decisions

- **Android:** keep Svelte, move to GPUI when its Android support is ready, or build a native interface over the Rust crates. Until this is decided, Android stays on Tauri and Svelte.
- **Apple platforms:** macOS could start directly on GPUI. It still depends on Apple hardware and signing.
- **Component library:** use GPUI Kit, or only parts of it. The choice needs a dependency review.
- **Video library:** use GStreamer or FFmpeg. Ganbaru already records voice with GStreamer on Linux. The choice needs a review of codecs, licenses, and what the Windows app must include.
- **Preview on Wayland:** use XWayland, a separate window, or wait for upstream support.
