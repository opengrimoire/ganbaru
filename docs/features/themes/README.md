# Themes

Themes define the application shell, Calendar surfaces, event palette, and contrast behavior through a validated registry. A theme is not a light or dark switch.

## Current scope

| Capability | Status |
| --- | --- |
| Immutable built-in light and dark themes | Implemented |
| User themes with full resolved snapshots and source palettes | Implemented |
| Import, export, duplicate, edit, seed reset, and engine rebake | Implemented |
| Stable 32-slot event palette | Implemented |
| Live preview, token isolation, contrast warnings, and responsive editor | Implemented |
| Font family and scale preferences | Implemented |
| Replication of user themes between your devices, with conflict choice | Implemented |

## Principles

- Stored event colors use stable slot identities, not copied hex values.
- Paint uses stored resolved snapshots, so engine upgrades never silently change a user theme.
- Source edits derive coherent token families and keep isolated (user-pinned) values.
- Effective canvas luminance decides runtime light or dark treatment, not the theme's name or label.
- Contrast feedback is visible and honest. The app never certifies an inaccessible palette.
- Imported themes cannot shadow built-in identities.
- Save and Cancel have complete snapshot semantics.

## Theme model

A theme contains:

- Stable identity and display name.
- Resolved app and Calendar token snapshots.
- Source colors used by the [color engine](color-engine.md).
- Per-token isolation flags.
- A 32-slot event palette plus fallback slot and blend canvas.
- Calendar default basis.
- Derivation engine version.

## Token catalog

`APP_TOKEN_KEYS` and `CALENDAR_TOKEN_KEYS` in `apps/client/src/lib/themes/definitions.ts` define the editable catalog. It currently has 35 app tokens and 7 Calendar tokens. Token identities are the compatibility contract; the counts are only a current fact.

User themes store every editable token as a resolved hex snapshot. Runtime-only colors (hover tints, borders, and similar paint details) derive from stored values. They are never exported or shown as editable rows.

The confirm signal for status dots, success labels, and addition counts derives from the confirm color. The app lifts or darkens it until it reads at 4.5:1 on the canvas, so a deep confirm fill on a dark theme never hides those marks.

Add a new editable token only for a stable, user-meaningful color decision; see the theme token rules in `AGENTS.md`. Adding, renaming, or removing an editable token requires, in the same change:

- A value for each built-in theme.
- Upgrade behavior for stored user themes and their seeds, with an explicit drop or mapping rule so dead values do not linger.
- Import and export validation.
- Editor placement.
- SQLite migration or cleanup.
- Tests, and an update to this section.

## Event palette

Every theme owns exactly 32 event-color slots with stable numeric identity. Calendar events and Quick notes store the slot index, so switching themes recolors them without rewriting records.

- Unknown slot values fall back to the theme's fallback slot.
- Reordering visible color controls never renumbers persisted slots.
- The blend canvas controls dimmed event variants. It follows the Calendar canvas unless isolated.

## Persistence

User themes and their seed snapshots are normalized SQLite records. Built-in light and dark themes live in code, never as rows. Import and persistence cannot insert their reserved IDs.

Theme selection follows these rules:

- The quick-toggle light and dark choices are portable preferences that follow the vault.
- The active theme ID, font family, and font scale are device preferences, so dark mode on one device never repaints another.
- Theme content never lives in preferences.
- Without a saved active theme, or when it no longer exists, startup uses the quick-toggle theme that matches the system color scheme. It does not save that choice.
- Deleting or discarding the active theme falls back to the built-in dark theme on the deleting device.

Platform bootstraps load configuration and user themes before they mount the app shell. Startup never depends on user themes: it skips a stored theme that fails validation, and a failed load leaves the built-in themes.

Native window and WebView backgrounds follow the active theme surface, so no white frame shows before the page paints. Android keeps the last surface for the next launch. On Android 12 and later, it also keeps the theme mode for the system launch splash.

### Seeds

A user theme keeps a seed snapshot for `Reset all to seed`. The seed is fixed when the theme is created:

- Duplicating creates a new independent seed.
- Import uses the imported content as its seed.
- Saving, rebaking, or resetting never changes the seed.

The seed records the engine version of its tokens. `Reset all to seed` restores that version with the seed values in one edit, so the app offers the rebake again after a reset. The editor buffer owns the reset, and the next save writes it as ordinary content. Export does not include seeds.

## Multiple devices

User themes replicate between your devices; built-in themes never do. User theme IDs are random UUIDs, so themes from different devices never collide. See [Sync](../../data/sync.md).

- Name and icon edits resolve to the latest edit.
- Theme content (tokens, event palette, blend canvas, Calendar defaults, and engine version) merges as one unit.
- When two devices save the same theme concurrently, both versions stay. The list marks the theme, and its editor shows each version with its device and time. The person picks one, and the pick applies on every device. To keep both, duplicate the theme before picking.
- A theme deleted on one device while another edited it becomes a recovery entry in the sync settings. Restoring it creates a new theme from the latest edit, which is also its seed.
- A dismissed engine upgrade stays dismissed on every device.
- When another device deletes the active theme, the device falls back as it does at startup.

An open editor keeps its buffer while synced changes arrive, and reloads the theme when the session ends. Save writes only the parts (name, icon, content) that the session changed, so synced edits to other parts survive.

- When a synced edit changed the same part differently, Save asks whether to save the edits as a new theme or to overwrite.
- When the theme was deleted meanwhile, Save stores the edits as a new theme with a unique name and tells the person.

## Import and export

Export writes deterministic, versioned JSON (`schemaVersion: 1`). It holds identity, snapshots, sources, isolation, event palette, Calendar defaults, blend canvas, and engine version. It excludes device-local selection preferences.

Import validates the whole object before it registers the theme and never applies part of it.

- Missing required values, invalid colors, malformed slots, or an unsupported schema version fail with a list of all problems.
- Import drops unknown token keys, so a stale token name does not block an otherwise valid theme.
- An imported theme always gets a fresh ID. A display name that is already taken gets a numeric suffix, so importing the same file twice keeps both copies.
- Themes from an older engine paint from their snapshots, and the app offers a rebake.

## Typography and density

Font family and font scale are Appearance preferences, not theme tokens. They apply with the active theme but keep their own device preference identity, so changing themes does not change reading comfort.

Layout density is not a theme dimension. A future density system needs explicit component and accessibility contracts, not arbitrary spacing tokens in imported color themes.

## Documentation map

- [Color engine](color-engine.md)
- [Theme authoring](authoring.md)
- [Calendar event colors](../calendar/README.md)
- [Data architecture](../../data/architecture.md)
