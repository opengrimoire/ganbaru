# Android architecture and capabilities

## Composition

Android uses the Tauri mobile library entry and a mobile-specific Rust composition root. Vite selects the mobile frontend graph before Svelte mounts, and a typed platform profile with an immutable capability registry keeps desktop-only behavior out of the Android runtime path.

The product uses one visible Activity and one WebView. Feature navigation happens inside the shared Svelte shell. Native services and providers do background or transfer work but never create competing application shells. Cross-window synchronization is a build-time no-op because there is only one WebView.

A WorkManager background sync pass reads its arguments on the calling JNI thread, then runs on a dedicated native thread with the same 2 MiB stack a desktop Tokio worker has and joins it before returning, because a pass needs more stack than a WorkManager thread is guaranteed and an overflow there would abort the process. Physical acceptance on a device is pending.

## Build-time exclusion

The Android artifact does not compile or initialize:

- Coding-agent provider processes, PTYs, terminals, Git workspaces, checkpoints, and filesystem observers.
- Working-folder Markdown and generic native path pickers.
- Rodio, desktop media controls, and loopback local-media hosting.
- Desktop process closing and browser native messaging.
- Desktop notifications, overlays, tray, detached windows, preview webviews, updater, and benchmark harness.

Exclusion at build time, rather than hiding controls in the UI, reduces artifact size and keeps dormant desktop authority from becoming reachable through a frontend mistake.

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
| Contacts and sharing | Person identity, contacts, received invitations, shared space access | Contacts, received invitations and their decline, a scope's access list and share summary, a project's private conversations, and agent publishing and grants, which are ordinary replicated writes; accepting, leaving, inviting, codes, access changes, sharing, and ownership transfer answer `desktop_only` because they need the desktop mailbox pass or a space proposal only the desktop sync service takes; private channels and direct conversations start through one of the person's enrolled computers, which founds them ([Conversations](../../features/chat/conversations.md)), and answer `no_enrolled_desktop` when no enrolled computer can |
| Settings | Shared portable preferences | Platform equivalents and direct special-access recovery |
| Updates | Version and release information | Distribution source owns installation and updates; desktop updater absent |

Future encrypted sync can make mobile a cross-device communication and review client. Remote execution must identify the authorized desktop or runner and never pretend work is executing on the phone.

## Feature ownership

Platform documentation defines only Android differences. Canonical feature behavior stays in [Calendar](../../features/calendar/README.md), [Projects](../../features/projects/README.md), [Notes](../../features/notes/README.md), [Chat](../../features/chat/README.md), [Pomodoro](../../features/pomodoro/README.md), [Music](../../features/music/README.md), and [Distraction blocker](../../features/distractions/README.md).

## Future iOS alignment

iOS should reuse portable contracts while supplying its own native storage, background execution, notification, media, and permission adapters. Android-specific services, Accessibility behavior, or filesystem assumptions do not define the iOS product.
