# What GPUI must cover

This document lists what the desktop interface needs, what the GPUI ecosystem offers, and what we must build. We last checked the external facts on 2026-12-26. GPUI changes fast, so check them again before each stage of the [plan](plan.md).

## State of GPUI

| Topic | December 2026 | Effect on Ganbaru |
| --- | --- | --- |
| Version | [0.3.0](https://docs.rs/gpui/latest/gpui/), pre-1.0, [with breaking changes between releases](https://github.com/zed-industries/gpui) | Pin the version and plan time for upgrades |
| License | Apache-2.0 | Compatible with AGPL 3.0 |
| Desktop | Linux, Windows, and macOS | Covers the current desktop targets |
| Android | No official support. A maintainer lists it as [work for later](https://github.com/mikayla-maki/gpui-projects/blob/main/projects/mobile.md) | Android cannot move yet |
| iOS | Experimental | Not a target today |
| Components | [GPUI Kit](https://github.com/longbridge/gpui-kit) 1.x, Apache-2.0, with more than 75 components | A strong base for lists, tables, docks, and forms |
| Accessibility | [Adapters for Windows UI Automation and Linux AT-SPI](https://gpui.rs/docs/app/accessibility/) | Possible, but each control needs an identifier, role, and name |
| Tests | [Simulated windows, input, and time](https://gpui.rs/docs/concepts/testing/) in `cargo test` | Can replace most component tests |

When Ganbaru started in March 2026, the newest release on crates.io was 0.2.2. Its documentation [recommended reading the Zed source code](https://static.crates.io/readmes/gpui/gpui-0.2.2.html) to learn the API. GPUI Kit reached 1.0 only in December 2026.

## Android

This is the largest gap. The Android app shows the same Calendar, Projects, Notes, and Chat views as desktop, inside a mobile shell.

The community project [gpui-mobile](https://github.com/itsbalamurali/gpui-mobile) runs GPUI on Android. It already covers touch, the keyboard, and a TalkBack adapter. It also has an [open crash](https://github.com/itsbalamurali/gpui-mobile/issues) when Android recreates the app screen. We do not want to base a daily productivity app on it yet.

## Work by feature

| Feature | Today | With GPUI |
| --- | --- | --- |
| Notes editor | Editable web content with our own block model | Custom editor. This is the hardest part |
| Chat timeline | Web layout with incremental loading | Virtual list and Markdown from GPUI Kit, plus streaming updates |
| Chat code editor | CodeMirror | Code editor from GPUI Kit |
| Chat terminal | xterm.js | A Rust terminal emulator and a custom view |
| Chat code review | Web diff library | Custom diff view |
| Chat browser preview | System webview | System webview, loaded on demand |
| Calendar grid, Gantt, and Kanban | Custom web layout and drag | Custom elements and drag |
| Local video in Music and Notes | Webview media support | Native playback, for example with [gpui-video-player](https://github.com/cijiugechu/gpui-video-player), which uses GStreamer |
| Audio in Notes and Quick notes | Webview media support | Native playback in Rust |
| Themes and localization | CSS variables and a TypeScript catalog | A shared format that both interfaces can read |

### Notes editor

GPUI Kit has a code editor and shows Markdown, but we found no ready editor for rich text blocks. We must build these parts:

- Selection across blocks.
- Input methods for languages such as Japanese and Chinese.
- Inline mentions, links, equations, and comments.
- Tables, drag, undo, and clipboard formats.
- Mixed left-to-right and right-to-left text.

### Browser preview

The [GPUI Kit webview](https://github.com/longbridge/gpui-kit/tree/main/crates/webview) is experimental and has limits that matter here:

- **Linux on Wayland:** not supported. The app must run through XWayland.
- **Windows:** menus and dialogs cannot appear above the page yet.
- **Linux on X11:** menus above the page need an alternative GPUI backend.

A separate preview window can avoid these limits, but it changes how the preview feels.

## Desktop services

Tauri supplies more than a window. The rewrite needs a replacement for each of these services:

- Tray icon. We found no tray type in the GPUI 0.3.0 API.
- Signed updates and installers for each platform.
- Single instance, file dialogs, and opening links.
- Break and idle overlays above other windows on every display. GPUI has [pop-up and Wayland layer windows](https://docs.rs/gpui/latest/gpui/enum.WindowKind.html), but layer windows need support from the desktop environment.

## Shared behavior

Small web behaviors become our work: text selection, focus order, scrolling, tooltips, animations, zoom, and responsive layout. Users notice when one of them feels wrong. For this reason, equal behavior needs manual checks on real Linux and Windows desktops, not only tests.
