# Theme authoring

This document covers how a person selects and edits themes.

## Theme selection

Appearance settings list the quick-toggle choices and all registered themes, built-ins first. The quick toggle can target custom light and dark themes, not only the built-in pair. A keyboard-accessible theme picker previews the highlighted theme. Confirming applies it, and cancelling restores the previous theme.

## Editor session

Opening a theme creates an in-memory authoring buffer and keeps the pre-edit snapshot. Every edit updates the buffer and the live preview. This includes sources, tokens, isolation, palette, metadata, Calendar defaults, reset, rebake, and direct JSON edits. Direct JSON edits cannot change the theme's identity.

The real app stays visible underneath where space permits, so users can test real surfaces. Compact layouts use a sheet or full-screen editor with Save, Cancel, and scrolling always reachable.

## Save, cancel, and reset

- **Save and apply** validates and persists the whole buffer in one operation and keeps the theme active. A failed save leaves the session retryable.
- **Cancel** restores the exact pre-edit registry and active theme. It removes a duplicate that the session created.
- **Reset all to seed** replaces the buffer with the seed snapshot. It stays unsaved until Save.

Closing the application with a dirty session asks for confirmation. Edits are never persisted before Save, so discarding is always truthful.

## Organization

The editor groups colors in a stable order: source colors, app canvas, Calendar surface, event palette, Calendar details, event panel, text, actions, and semantic status colors. Stored rows are keyed by identity, not position. Source controls explain which token families they drive. Token rows show the resolved color and isolation. Runtime-only colors never appear as editable rows.

All 32 event slots stay visible with stable identity. Editing a slot previews events that use it. Visual reordering never changes persisted slot identity.

## Contrast feedback

Warnings update live and link to the affected control where possible. They cover text and surface pairs, event labels, semantic actions, and focus visibility. Low-contrast themes can still be saved because themes are user-authored, but the app never hides the risk or labels the theme accessible. See [Color engine](color-engine.md#contrast).

## Accessibility

Every color field has a text value and keyboard operation. Isolation, warnings, selected state, built-in protection, and dirty state never rely on color alone. Live preview never steals focus from the active control.
