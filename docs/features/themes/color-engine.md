# Theme color engine

The color engine derives coherent resolved tokens from a small source palette. It keeps isolated user edits and stable event-slot identity.

## Source palette

Primary sources are app canvas, app ink, primary action, and the semantic destructive, confirm, and warning background and text pairs. Calendar defaults derive from a selected basis:

- Light.
- Dark.
- App canvas.
- Custom Calendar basis.

The resolved Calendar canvas stays an ordinary editable token and can be isolated.

## Resolved snapshots

Source colors drive edits and rebakes, not every paint. The registry paints the stored resolved app and Calendar snapshots, then derives runtime-only colors. This keeps existing themes stable across engine upgrades and allows exact import and export.

## Source-edit cascade

Changing a source recomputes the non-isolated tokens of that source family. Tokens in unrelated families stay unchanged. The cascade updates the authoring buffer as one coherent edit.

Semantic background and text pairs keep their intended relationship. Derived action and status aliases cannot drift into hidden independent overrides that the editor does not expose.

## Isolation

An isolated token is user-pinned: source edits and rebakes leave its resolved value unchanged. Turning isolation off returns the token to the next applicable source cascade. It keeps the current value until then, unless the UI explicitly offers and explains a discard.

Isolation state is part of theme persistence and export. Runtime-only colors cannot be isolated because they are not authored snapshot rows.

## Color spaces and derivation

Derivation uses perceptual operations for lightness and mixing, not raw channel addition. App-canvas Calendar defaults apply a direction-aware lightness offset, so the Calendar stays distinct in light and dark themes.

Exact constants live in source. Derivation must give:

- Deterministic output for identical source, snapshot, isolation, and engine version.
- Valid bounded colors for every result.
- Monotonic lightness where the UI describes a lighter or darker relation.
- No change to isolated tokens.
- Stable semantic foreground and background pairs.

## Luminance and runtime mode

The effective app canvas decides whether the runtime uses light or dark platform treatment. Theme identity and user labels do not override actual luminance.

This decision drives native window treatment, system bar contrast, dark CSS compatibility, and controls that need a binary mode. The threshold is versioned with the engine when a change would materially alter existing themes.

## Contrast

The engine checks every meaningful foreground and background pair. This includes text, controls, focus rings, semantic actions, event labels, and panel surfaces. Warnings name the affected pair and the measured problem.

Warnings never change authored colors. The editor can offer a derived repair, but applying it is an explicit edit. The app never presents decorative surfaces as if they meet text contrast requirements.

Shared tooltips contrast with the stable containing surface, not a control's temporary hover or selection fill.

## Engine versions and rebaking

Each user theme records the engine version that produced its snapshot. When the current engine is newer, the theme keeps painting from its stored snapshot, and the editor offers a rebake.

Rebake derives non-isolated tokens from stored sources with the current engine. Isolated tokens, event-slot identities, user metadata, and compatible explicit Calendar choices stay unchanged. The user previews the result and must save it.

Dismissing an upgrade notice is separate from applying a rebake. A later engine version can show a new notice without reviving a dismissed older one.
