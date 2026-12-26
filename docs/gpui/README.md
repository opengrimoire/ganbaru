# Why Tauri and Svelte, and when GPUI

**Status: Planned.** Ganbaru uses Tauri v2 and Svelte 5 today, and we want to rewrite the desktop interface in Rust with [GPUI](https://github.com/zed-industries/gpui). As of December 2026, the goal is to start in the coming months. We do not promise a date.

## Short answer

**Why is Ganbaru not a full Rust app with GPUI already?** Because the first problem was to find the right product, not the fastest way to draw it.

- **Iteration:** a web interface let us change layouts, flows, and whole features many times until the experience felt right.
- **Mobile:** GPUI had no official Android support when the project started, and it still has none. Tauri let one codebase prove the idea on Linux, Windows, and Android.
- **Reach:** the same choice kept the app easy to extend for months, across Calendar, Projects, Notes, Chat, Music, and sync.

**Are there plans to move to GPUI?** Yes, for desktop. The design is now much clearer, most of the logic is already Rust, and GPUI has matured. We expect lower memory use over a long day and one language from the database to the pixels.

**Was Tauri a mistake?** No. It gave us a working product to rewrite. Without it, we would have spent those months building interface parts for features that we later changed.

## Common questions

### Is Ganbaru not a Rust app already?

Mostly, below the interface. In December 2026 the repository has:

| Part | Lines, approximate | In a desktop rewrite |
| --- | --- | --- |
| Rust crates that do not depend on Tauri, tests included | 740,000 | Stay |
| Rust in the Tauri package, tests included | 270,000 | Adapted in part |
| Svelte and TypeScript interface | 450,000 | Rewritten for desktop |
| Interface tests | 180,000 | Rewritten for desktop |

Storage, sync, encryption, recurrence, Focus execution, and coding-agent sessions already run in Rust. The rewrite replaces how the app draws and handles input, not what it does. Interaction logic that is still in TypeScript moves to Rust too.

### Is Tauri the same as Electron?

No. Electron ships its own copy of Chromium and a Node.js runtime with each app. Tauri uses the webview of the operating system and a Rust backend. Ganbaru chose Tauri over Electron from the start for three reasons:

- **Rust:** the core of the app is written in a language that prevents many memory and concurrency errors before the app runs.
- **Memory:** the app does not run its own copy of Chromium.
- **App size:** the installed app is smaller, because it does not include a browser.

A webview still costs memory, and that is the part we want to remove. See [Expected gains](gains.md).

### Discord is moving to GPUI. Why not do the same now?

Discord released its Rust client to [early access](https://discord.com/blog/discord-patch-notes-december-14-2026) on December 10, 2026. Discord reports [up to 90% faster startup](https://discord.com/blog/discord-update-december-22-2026). This suggests that GPUI can carry a large app, and that encourages us. Three details matter:

- Discord uses GPUI on desktop only. Its mobile apps [keep native interfaces and share Rust code](https://bool.dev/news/detail/discord-rust).
- It still uses the system webview for embedded content such as YouTube and Activities.
- It rewrote an established product, not an early prototype.

We intend to follow the same order: prove the product first, then rewrite the interface.

### Will the app be 100% Rust, with no webview?

The interface will be, on desktop. The Chat browser preview shows real web pages, so it needs a browser engine. That webview will load only while a preview is open, instead of running all day. Local video may also use a webview while it plays. That is [not decided](plan.md#open-decisions).

### Will I lose features or data?

No feature removal is planned, and the vault format does not depend on the interface. The current app keeps shipping until the new one can replace it.

### What about Android?

Android stays on Tauri and Svelte for now. The mobile path is an [open decision](plan.md#open-decisions), because GPUI does not officially support Android.

### Why not migrate screen by screen?

A mixed app would run both interface systems at once. It would use more memory until the last screen moved, and it would add bugs between the two. See [Why not a mixed app](plan.md#why-not-a-mixed-app).

## Documents

- [Expected gains](gains.md): what we measured, what should improve, and what will not.
- [What GPUI must cover](gaps.md): the features that need new work, and the current platform limits.
- [Rewrite plan](plan.md): stages, conditions to continue, and open decisions.
