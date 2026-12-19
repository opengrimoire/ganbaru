# Android architecture and capabilities

This document describes how the Android build is composed, which desktop code it excludes, and how each shared domain adapts to Android. Feature behavior stays in the feature docs; this document records only Android differences.

## Composition

Android uses the Tauri mobile library entry and a mobile-specific Rust composition root. Vite selects the mobile frontend graph before Svelte mounts. A typed platform profile with an immutable capability registry keeps desktop-only behavior out of the Android runtime path.

The product uses one visible Activity and one WebView. Feature navigation happens inside the shared Svelte shell. Native services and providers do background or transfer work but never create competing application shells. Cross-window synchronization is a build-time no-op, because there is only one WebView.

[Native services and data](native-services-and-data.md#deferrable-work) describes how a WorkManager background sync pass runs.

## Build-time exclusion

The Android artifact does not compile or initialize:

- Coding-agent provider processes, PTYs, terminals, Git workspaces, checkpoints, and filesystem observers.
- Working-folder Markdown and generic native path pickers.
- Rodio, desktop media controls, and loopback local-media hosting.
- Desktop process closing and browser native messaging.
- Desktop notifications, overlays, tray, detached windows, preview webviews, updater, and benchmark harness.

Build-time exclusion reduces artifact size. It also keeps dormant desktop authority unreachable through a frontend mistake, which hiding controls in the UI cannot do.

## Shared capability matrix

| Domain | Shared contract | Android adapter or restriction |
| --- | --- | --- |
| Vault | Marker, configuration, SQLite, managed assets | Application-private default, document-tree import, portable backup and restore, secure LAN enrollment with snapshot bootstrap and concurrent sync |
| Calendar | Events, recurrence, reminders, projects, active runs | Native notification and alarm projection |
| Projects | Full local planning and task views | Responsive UI, no local coding working-folder execution |
| Notes | Pages, blocks, databases, history, links, assets | Responsive UI, document picker for bounded files, no working-folder Markdown |
| Chat | Channels, messages, replies, search, drafts, scheduling | Provider-free communication and existing review activity only, plus a read-only live view of work an enrolled desktop runs, pulled from that desktop on the LAN; no Codex, Claude, Cursor, Grok, OpenCode, shells, terminals, or Git |
| Pomodoro | Canonical accepted runs, history and recovery in `ganbaru-pomodoro` | Commitment reminders, accepted-phase deadline alarms and ongoing notification |
| Music | Canonical library, playlists, assignments, player state | Selected document tree and Media3 local audio; soundscapes through the shared native engine with copied local loops |
| Distraction blocker | Shared rule and usage-limit intent | Selected packages, Usage Access, Accessibility Home action, native journal, combined usage across devices |
| Contacts and sharing | Person identity, contacts, received invitations, shared space access | Allowed: contacts, received invitations and their decline, a scope's access list and share summary, a project's private conversations, and agent publishing and grants (ordinary replicated writes). Accepting, leaving, inviting, codes, access changes, sharing, and ownership transfer answer `desktop_only`, because they need the desktop mailbox pass or a space proposal that only the desktop sync service takes. Private channels and direct conversations start through an enrolled computer of the person, which founds them ([Conversations](../../features/chat/conversations.md)); they answer `no_enrolled_desktop` when no enrolled computer can |
| Settings | Shared portable preferences | Platform equivalents and direct special-access recovery |
| Updates | Version and release information | Distribution source owns installation and updates; the direct APK channel installs verified releases itself ([Distribution and updates](validation-and-release.md#distribution-and-updates)); desktop updater absent |

Encrypted sync, implemented in source with physical multi-device acceptance pending, makes mobile a cross-device communication and review client. Agent work that the phone starts runs on an enrolled desktop, when one can run it ([Which device runs the work](../../features/chat/agents-and-coordination.md#which-device-runs-the-work)). Remote execution must identify the authorized desktop or runner and never pretend that work runs on the phone.

## Feature ownership

Platform documentation defines only Android differences. Canonical feature behavior stays in [Calendar](../../features/calendar/README.md), [Projects](../../features/projects/README.md), [Notes](../../features/notes/README.md), [Chat](../../features/chat/README.md), [Pomodoro](../../features/pomodoro/README.md), [Music](../../features/music/README.md), and [Distraction blocker](../../features/distractions/README.md).

## Future iOS alignment

iOS should reuse portable contracts and supply its own native storage, background execution, notification, media, and permission adapters. Android-specific services, Accessibility behavior, or filesystem assumptions do not define the iOS product.
