# Feature documentation

Feature documents describe intended product behavior and the reasons behind it. They are normative, except for sections labeled as current implementation status. This page owns the current status of each feature. Status labels (Implemented, Partial, Planned, Deferred) follow the [documentation status vocabulary](../README.md#status-language).

Source paths, schema inventories, cache tuning, device test matrices, and delivery history belong in architecture, data, performance, testing, or roadmap documentation. Feature specs keep security bounds and limits when those bounds affect user expectations or protect durable data.

## Current and active domains

| Domain | Status | Documentation |
| --- | --- | --- |
| Calendar | Partial | [Calendar](calendar/README.md) |
| Pomodoro | Partial | [Pomodoro](pomodoro/README.md) |
| Projects | Partial | [Projects](projects/README.md) |
| Notes | Partial | [Notes](notes/README.md) |
| Chat | Partial | [Chat](chat/README.md) |
| AI integrations | Partial | [AI integrations](ai/README.md) |
| Distraction blocker | Partial | [Distraction blocker](distractions/README.md) |
| Music | Partial | [Music](music/README.md) |
| Themes | Implemented | [Themes](themes/README.md) |
| Localization | Partial | [Localization](localization.md) |
| Workspace tabs | Partial | [Workspace tabs](workspace-tabs.md) |
| Quick notes | Implemented | [Quick notes](quick-notes.md) |
| Dictation | Partial | [Dictation](dictation.md) |
| Notifications | Implemented | [Notifications](notifications.md) |
| Profile | Implemented | [Profile](profile.md) |
| Contacts and invitations | Partial | [Contacts and invitations](collaboration/README.md) |

### Multiple devices and sharing

Your devices share a vault with no owner and no read-only copy. Each device starts from a snapshot copy of the synced vault and then writes every domain. See [Sync](../data/sync.md).

- Quick notes, portable preferences with the profile picture, user themes, contacts, the Music library, Projects with working folder bindings, Calendar, distraction rules, daily distraction usage totals, distraction block history, Focus history with device activity, and Chat organizational content sync concurrently and are editable on every device. Android also exchanges in the background.
- Notes replicates in full (structure, databases, comments and suggestions, and assets) and is editable on every device. Text merging is planned.
- A Notes page, a project, a Chat channel, or a Chat conversation can be shared with contacts, directly or through the sharer's relay. These are the kinds a release shares; see [Contacts and invitations](collaboration/README.md).
- Devices follow coordinator address changes, find the coordinator on the LAN, and connect over private and overlay networks such as Tailscale. While the coordinator is off, devices exchange directly with each other on the LAN.
- An anchor desktop orders device enrollment and removal, with admin roles, a recovery kit, anchor handover, quarantine, and late changes from removed devices.
- Devices compact acknowledged operations once every counted device holds them, and collect unreferenced managed assets daily.
- A vault lock keeps a second Ganbaru app out of an open vault.

This is implemented in source, with physical multi-device acceptance pending. An optional [self-hosted server](../platforms/server/README.md) delivers beyond the LAN as an encrypted relay or an always-on anchor, implemented in source with physical acceptance pending.

## Planned product surfaces

- [Diary](diary.md)
- [Edge panel](edge-panel.md)
- [Sleep alarm](sleep-alarm.md)
- [Work environments](work-environments.md)

## Deferred product surfaces

- [Gamification](gamification.md)

Platform-specific behavior lives under [platform documentation](../platforms/README.md). Data ownership and persistence rules live under [data documentation](../data/README.md). Pure logic that can be specified independently of UI or persistence lives under [algorithms](../algorithms/README.md).
