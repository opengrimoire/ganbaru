# Roadmap

This roadmap records delivery horizons, not implementation history or feature design. Ganbaru develops several domains in parallel, so the roadmap groups work by outcome instead of numbered phases. The [feature index](features/README.md) and feature specifications own detailed behavior and current status.

## Implemented foundation

The repository has a substantial local desktop and Android foundation:

- A Svelte 5 and Tauri v2 application with separate desktop and mobile composition roots.
- An active-vault model with embedded SQLite migrations, managed assets, and portable folder identity.
- Calendar planning with recurrence, iCalendar import and export, notifications, and project links.
- Pomodoro rhythms with durable runs, idle and suspend handling, adaptive decisions, and progress surfaces.
- Projects with planning views, tasks, dependencies, custom fields, templates, scheduling links, and history.
- Notes with pages, blocks, databases, templates, links, comments, assets, history, and transfer workflows.
- Quick notes, English and Spanish localization, profiles, and customizable themes.
- Project channels over durable native coding-agent sessions, with workspace tools, terminals, checkpoints, review, and per-channel agent access.
- Local Music libraries and playlists with desktop and Android playback, plus YouTube and Spotify on desktop.
- Chromium website blocking, desktop application blocking, and consented Android application enforcement.
- An adaptive Android shell covering the main features, portable backup and restore, and notifications.
- Device sync between one person's desktop and Android devices, with physical multi-device acceptance pending:
  - Adding devices over a private LAN with a snapshot copy.
  - Concurrent sync, editable on every device, with no vault owner. It covers Quick notes, portable preferences, user themes, contacts, the Music library, Projects with working folder bindings, Calendar, distraction rules, daily distraction usage totals, distraction block history, Focus history with device activity, Chat organizational content, and Notes in full.
  - Exchange through the coordinator desktop and directly between members on the LAN.
  - Anchored device authority: removal, quarantine, late changes, anchor handover, and a recovery kit.
  - Acknowledgements, operation body compaction, managed asset collection, and a cross-process vault lock.
  - Android background passes, coordinator address refresh, DNS-SD discovery, and overlay networks such as Tailscale.
- Contacts with trust scopes. In source, contacts can share Notes pages, projects, Chat channels, and Chat conversations through shared spaces. Physical two-person acceptance is pending.

Implemented does not mean release-complete on every platform. The [feature index](features/README.md) and [Android platform document](platforms/android/README.md) identify partial areas and platform limits.

## Active completion work

These domains have useful implementations but still need hardening or missing product slices.

### Calendar and Pomodoro correctness

Complete physical desktop and Android acceptance of scoped Calendar edits, deletion and Undo, recurrence, Focus transitions, idle and suspend handling, and notification delivery.

See [Calendar](features/calendar/README.md) and [Pomodoro](features/pomodoro/README.md).

### Concurrent device synchronization

The sync engine, signed operation log, installation writers, anchored authorization log, and LAN hub and member exchange exist. All domains listed under device sync above sync concurrently and are editable on every device. Portable preferences include the profile picture.

Remaining work:

- Physical multi-device acceptance.
- Anchoring Chat history granted from a point to a converged position before release. See [Chat security](data/security/chat.md#revocation).
- Physical acceptance of the optional user-hosted relay and always-on anchor.

Merging text saved concurrently in one block is planned, and character-level merging is deferred. Such edits stay a conflict card. See [Sync](data/sync.md).

### Human collaboration

These parts exist in source: contacts, shared spaces for Notes pages, projects, Chat channels, and Chat conversations, invitations and invitation codes, access levels, removal, stopping sharing, and ownership transfer. Collaboration is separate from syncing one person's devices. Delivery goes through the sharer's relay.

Remaining work:

- Groups.
- Calendar invitations.
- Notes folder sharing.
- Direct conversations outside a shared project.
- Telling the sender of a decline.
- The history boundary at acceptance.
- Physical two-person acceptance.

See [Contacts and invitations](features/collaboration/README.md), its [user guide](features/collaboration/guide.md), and [Collaboration security](data/security/collaboration.md#known-limits).

### Android release readiness

- Complete physical-device and emulator acceptance, including gesture navigation and predictive Back.
- Provision durable signing and finish distribution preparation.
- Complete remaining attachment transfers and encrypted scheduled backup.
- Keep notifications, background focus, media, and blocking reliable across Android versions and manufacturers.

See [Android](platforms/android/README.md).

### Projects and Notes maturity

- Finish incomplete planning, database, editor, transfer, and history workflows without weakening the source-of-truth model.
- Keep large collections bounded as they grow.
- Refine project-to-Calendar and project-to-Notes transitions around accepted commitments instead of duplicated state.

See [Projects](features/projects/README.md) and [Notes](features/notes/README.md).

### Chat and local agent execution

- Finish the user-facing agent, mention, reply-thread, scheduling, and access-review flows.
- Harden provider recovery, workspace observation, scratch cleanup, checkpoints, and review across supported providers.

See [Chat](features/chat/README.md), [AI integration](features/ai/README.md), and [Chat access control](data/access-control.md).

### Music and the distraction blocker

- Complete local library repair and assignment workflows and Android background playback reliability.
- Finish physical acceptance of YouTube and Spotify playback in browser tabs, then decide how Android plays them.
- Complete blocking rule coverage, diagnostics, and false-positive recovery across platforms.

See [Music](features/music/README.md) and [Distraction blocker](features/distractions/README.md).

## Next product outcomes

These complete missing parts of the core anti-procrastination and anti-burnout loop.

### Diary and sleep routines

Morning and evening diary flows with mood and energy baselines, and an Android sleep alarm. See [Diary](features/diary.md) and [Sleep alarm](features/sleep-alarm.md).

### Human work environments

Saved desktop environments prepare applications, browser resources, Music, distraction rules, and project context when a Calendar occurrence begins. They never grant AI execution authority. See [Work environments](features/work-environments.md) and [Edge panel](features/edge-panel.md).

### Structured project delegation

Reviewable planning proposals, task-linked agent runs, assignment and review workflows, and sustainable work-in-progress limits, on top of Projects and Chat. A person approves commitments before Projects or Calendar change. See [Guided planning and review](features/projects/guided-planning.md) and [Agents and coordination](features/chat/agents-and-coordination.md).

## Later outcomes

### General BYOK assistants and external access

Hosted and local BYOK assistants use the same agent, permission, and provenance model. A separately authorized external MCP service follows the same model. Native coding-provider trust is never reused as general Ganbaru authority. See [AI integration](features/ai/README.md).

### Native desktop interface

A rewrite of the desktop interface in Rust with GPUI, on the existing domain crates and vault format. A prototype of the Notes editor and the Chat timeline comes first, and the goal is to start it in the months after December 2026. Android stays on Tauri and Svelte until its path is decided. See [the GPUI plan](gpui/README.md).

### Additional platforms and interoperability

- macOS and iOS after Apple hardware and release infrastructure are available.
- Firefox after shared browser-rule semantics and native-host packaging are stable.
- Broader iCalendar conformance backed by fixtures and evidence.
- A command line for everyday use of a vault, as subcommands of the desktop `ganbaru` binary. `ganbaru-server` stays the separate self-hosted server program.

See [Platforms](platforms/README.md) and [iCalendar compatibility](interop/icalendar/README.md).

## Deferred

Gamification stays deliberately deferred. It must reflect genuine progress, protect recovery, avoid paid chance mechanics, and never become a prerequisite for the core app. See [Gamification](features/gamification.md).

## Dependency rules

- Diary and sleep build on the existing vault, notification, Calendar, Pomodoro, and Android foundations.
- Work environments depend on stable Calendar activation, Music, and anti-distraction adapters.
- Structured delegation depends on Projects, Notes, Chat, and access control.
- BYOK assistants and external MCP depend on the same identity, authorization, and provenance rules as local coordination.
- Apple platform releases depend on build and signing capability, not on unrelated feature completion.
