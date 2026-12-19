# Diary

**Planned.** Diary is a private reflection feature with short morning and evening entries. It helps the user notice patterns without turning mood, energy, or rest into performance scores.

## Morning entry

The user opens the morning entry manually or after a future sleep-alarm dismissal. It captures:

- Mood on a small optional scale.
- Energy on a small optional scale.
- Self-reported sleep quality.
- A short intention or a selected planned task.

A sleep suggestion must use explicit bedtime or sleep-window information and carry an estimate label. Alarm configuration time is not bedtime and never counts as sleep duration.

After the entry, the app can show the day's Calendar occurrences and an optional morning routine. The user can always skip the entry.

## Evening entry

The evening entry can capture:

- What went well.
- What was difficult.
- Optional free-form reflection.
- One priority for the next day.

A wind-down summary uses neutral planning language. It does not grade the day, shame incomplete work, or optimize for time spent in the app.

## Storage

Diary entries are SQLite rows in the vault database, like Notes. They get the same transactions, device sync, conflict handling, history, and encrypted backups as every other personal domain. Export writes Markdown to a location the user picks; the export is never the canonical entry. See [data architecture](../data/architecture.md).

## Privacy and personal baselines

Mood, energy, rest, and reflection are highly private. Project membership never gives raw diary data to a project channel, collaborator, manager workflow, report, or shared AI context package.

An explicitly authorized personal AI action may use a bounded derived capacity signal or selected entries. The UI states what leaves the device and which provider receives it. Local trends are suggestions, not medical conclusions or measures of personal value.

See [Sleep alarm](sleep-alarm.md) and [AI integrations](ai/README.md).
