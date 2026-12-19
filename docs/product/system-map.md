# System map

This document defines the ownership boundaries between Ganbaru systems. It stops integrations from creating competing sources of truth. Feature specifications own the detail.

## Canonical owners

| Concern | Canonical owner | Other systems may do |
| --- | --- | --- |
| Time, availability, reminders, and reservations | Calendar | Propose events, link records, and read authorized capacity |
| Focus rhythm and completed focus history | Pomodoro | Start from an eligible Calendar occurrence and publish bounded progress |
| Tasks, dependencies, assignment, review, and requirement history | Projects | Accept reviewed proposals and link execution or schedule records |
| Pages, blocks, databases, comments, and durable research | Notes | Export derivative context and link other application records |
| Lightweight capture cards | Quick notes | Promote or copy content through an explicit user action |
| Communication, mentions, replies, and decision provenance | Chat | Propose typed changes to Projects, Notes, and Calendar |
| Provider turns, tools, terminals, artifacts, and checkpoints | Execution sessions | Report normalized activity beneath an authorized Chat work thread |
| Browser and application blocking rules and evidence | Distraction blocker | React to Pomodoro and environment state without owning either |
| Playlists, media library, playback state, and media controls | Music | React to Calendar and Pomodoro context |
| Human workspace setup | Work environments (planned) | Activate configured apps, tabs, Music, and anti-distraction policy |
| Identity presentation | Profile and participant records | Resolve names and avatars without rewriting historical content |

## Important transitions

### Calendar and Pomodoro

A Calendar event can carry Pomodoro configuration. Starting focus creates Pomodoro history. It does not change past Calendar data. Editing or deleting a protected active event follows the Calendar and Pomodoro continuity rules, and never erases recorded work.

### Projects and Calendar

Projects can store target dates, dependencies, estimates, and hard deadlines. Calendar stores actual reservations and availability. Projects can propose a new schedule, but only an accepted Calendar operation changes scheduled time.

### Projects, Notes, and Chat

Projects stores committed work. Notes stores specifications and research. Chat stores discussion and provenance. A message or plan becomes a task, note update, or schedule change only through a typed, reviewable transition.

### Chat and execution sessions

Channels and reply threads outlive provider sessions. A coding-agent run has one authorized execution target and a frozen authorization revision. Provider identity, model, and continuation state are execution metadata, not organizational participant identity.

### Pomodoro, the distraction blocker, and Music

Pomodoro phase changes can activate or relax configured distraction rules. They can also pause, resume, or switch Music, as the user's settings say. Neither subsystem may infer broader authority from the timer alone. This matters most on Android, where operating-system access requires separate consent.

### Calendar and work environments (planned)

An eligible Calendar occurrence can activate a human work environment. The environment may open applications, prepare browser tabs, choose Music, and apply anti-distraction policy. It never grants an AI agent folder or shell access.

### Diary, sleep, and future AI (planned)

The future sleep flow can open morning or evening diary prompts. Diary data remains private user content. Any later AI analysis is opt-in, permission-bounded, and replaceable without changing diary ownership.

### Sync and collaboration

Adding a device on the local network gives it one complete copy of the vault. After that, concurrent synchronization distributes authorized canonical data between every device. Collaboration shares Notes pages, projects, Chat channels, and Chat conversations with contacts as shared spaces. Neither replaces local storage with a hosted source of truth. The [feature index](../features/README.md) owns the synced domains and their status.

Search, reports, mentions, exports, notifications, and AI context must enforce the same resource visibility as direct reads.

## Integration rule

When you add an integration, identify these parts:

- The canonical owner.
- The record that starts the transition.
- The proposed transition.
- The authority check.
- The audit record.
- The failure behavior.

If two systems would both become authoritative for the same fact, redesign the boundary before implementation.
