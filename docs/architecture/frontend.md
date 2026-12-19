# Frontend architecture

The frontend is a plain Svelte 5 application built with Vite. It is not SvelteKit and has no server-rendering layer. Desktop and mobile builds share one workspace but enter through different composition roots. This document owns the frontend layers, the file naming and placement rules, the state model, and the loading boundaries.

## Entry points

`apps/client/src/main.ts` selects a virtual platform entry. Desktop uses `main-desktop.ts` and `App.svelte`. Mobile uses `main-mobile.ts` and `MobileApp.svelte`. The build-time selection keeps desktop-only imports out of Android production assets, so the app never needs to hide unsupported controls at runtime.

The shell owns cross-feature navigation and shows only the selected primary surface. It keeps some hidden views mounted so that switching back rebuilds nothing:

- Desktop keeps the two most recently shown other main views mounted, hidden with `display: none` and inert. It drops the least recently shown view first, so memory over a long day stays bounded.
- A kept desktop view still applies data changes but runs no timers and takes no keys or focus. It ignores the zero sizes that a hidden box reports, so it returns without a jump or a stale layout.
- Android keeps the bottom bar places it left in the same way, one instance per place. Their open sheets and pickers stay out of Android Back until they show again.
- Android releases the kept places and the tab switcher images when the system trims memory while the app is out of sight. The images load again at idle after the app returns. Each place mounts again when next shown, with its saved state and scroll.

Loading follows the platform:

- Desktop loads its common surfaces eagerly and prepares the main workspaces before mounting, so first navigation is immediate.
- Android makes Calendar usable first, then prepares the other surfaces in prioritized background batches. An early navigation reuses the preparation in flight.
- Both platforms load heavy or uncommon workflows on demand.
- Without an active vault, desktop boot loads only setup and add-device onboarding, not the feature roots.

Production bundle contracts protect these resident and lazy boundaries.

The desktop main window starts hidden. The app reveals it only after the selected root has mounted with theme, locale, and required fonts ready, so the user never sees an unstyled or half-laid-out window. The reveal paints the native window in the root's background. On Linux, the WebView stays hidden until the window manager has applied the initial maximize, so the page never paints into part of the screen. A native timeout remains as failure recovery. Other tab windows and Pomodoro overlays never reveal the main window or prepare its workspaces.

## Source organization

The frontend uses four broad layers under `apps/client/src/lib/`:

- `components/` contains Svelte presentation and interaction surfaces.
- Domain folders such as `calendar/`, `chat/`, `notes/`, `music/`, `pomodoro/`, and `projects/` contain pure helpers, contracts, validation, and view models.
- `api/` contains typed wrappers around Tauri commands and asset URL handling.
- `stores/` contains stateful Svelte rune controllers for runtime domains that need a shared lifecycle.

Naming and placement rules keep the tree predictable:

- Put layers first at the top of `lib/`, and domains first inside each layer, for example `chat/review/`, `notes/blocks/`, and `api/notes/`.
- Non-component modules use kebab-case. Only files that use runes take the `.svelte.ts` suffix.
- A large store keeps its entry file at the `stores/` root (`stores/notes.svelte.ts`) and its private modules in a same-named subfolder (`stores/notes/`).
- A folder barrel is `folder/index.ts`. File names do not repeat their folder name.
- Imports use `./` within the same folder and `$lib/` otherwise. Modules swapped by platform aliases keep the `$lib/` form.
- Platform variants are `name.mobile.ts` beside `name.ts`, or `Name.mobile.svelte` beside `Name.svelte`. Alias keys in `vite.config.ts` select them.
- Components are PascalCase and grouped by feature under `components/`. Their subfolders mirror the matching `lib/` domain folders where one exists.
- Shared primitives live in `components/ui/`. Logic that is not tied to one feature surface lives in `lib/`, not `components/`.
- Svelte test harnesses are `*Harness.test.svelte` and stubs are `*Stub.test.svelte`. Component tests use `Subject.aspect.test.ts` when one subject has several test files.

Components never duplicate command contracts or parse unknown backend values ad hoc. Untrusted or versioned responses pass through bounded validation before they enter typed state.

`components/collections/` owns the presentation and interactions that Notes databases and Projects collections share. It accepts typed callbacks and snippets and imports no Notes or Projects store or API. Each domain keeps its own data loading, validation, and writes. See [shared collection behavior](../features/collections.md).

## State model

Svelte runes hold in-memory presentation state. Native services load durable user data, and typed commands persist it. A store can cache, coordinate, or optimistically present data, but it never becomes a second source of truth.

Deep `$state` values are proxies. The Android WebView's `structuredClone` rejects them, although desktop WebKitGTK accepts them. Copy data that may come from state with the shared `cloneData` helper, or `$state.snapshot` in rune files. Never call `structuredClone` on it directly.

Scope state to the smallest useful owner:

- Component-local state for transient interaction.
- Domain controllers for a mounted feature or shared runtime.
- App-level stores for the active vault, theme, locale, Pomodoro, Music, and other truly global lifecycles.
- Device-local preferences for presentation details that should not synchronize with the vault.

A change between responsive variants preserves active drafts, selections, scroll intent, and open workflows.

The Notes workspace can show a main pane and a preview pane. Each pane has its own editor session, passed to descendants through Svelte context. An interaction in one pane therefore cannot change the other pane's document. Notes database snapshots live in a bounded process-local session that survives unmounting. A successful write invalidates it. The [database feature contract](../features/notes/databases.md) owns its restoration rules.

## UI foundations

Handwritten shared primitives live under `components/ui/`: dialogs, selects, checkboxes, switches, pickers, tooltips, and toasts. Shared surface, row, and field utilities live in `ui-foundations.css`. Product components compose them and never restyle one-off copies. Tailwind CSS provides layout utilities, and semantic CSS variables provide theme colors. [UI foundations](ui-foundations.md) owns the rules for panels, menus, dialogs, rows, fields, and controls.

The app validates themes before it applies them. Feature code uses semantic tokens, not palette values. See [Themes](../features/themes/README.md).

## Localization

User-facing text goes through the typed catalogs under `lib/i18n/messages/`. English is the resident fallback, and other locales load when selected. Catalog shape tests keep the locale modules aligned.

Dates, times, numbers, lists, plural forms, and relative values use locale-aware helpers. Explicit language names appear as autonyms. Stored identifiers and protocol values stay locale-neutral. Visible errors resolve through `lib/i18n/user-errors.ts` and the Chat resolver in `lib/chat/error-presentation.ts`. The UI never shows backend error text. See [Localization](../features/localization.md).

## Responsive and platform behavior

Shared components adapt through capability inputs and layout constraints. Platform authority comes from the selected composition, not from viewport width. A narrow desktop window does not become Android, and a large Android tablet does not gain desktop process or filesystem authority.

Prefer container-aware layout, visible touch targets, bounded sheets and popovers, and recoverable behavior at the minimum window size. Give hover, pointer precision, detached windows, and keyboard shortcuts an alternative where the platform does not guarantee them.

## Loading and performance

Primary navigation renders useful chrome before deferred data resolves. Expensive editors, diagnostics, transfer workflows, syntax grammars, and large catalogs stay lazy. Make one resident only when measurement shows that it improves a common interaction at acceptable cost.

Project task detail is resident in the Projects route. Opening a task or a new task draft is a primary interaction and must not wait on a code load. Its per-task data still loads on open.

Visible-window queries, pagination, virtual lists, bounded caches, and latest-wins request handling keep render cost independent of total stored history. The app computes expensive derived data, such as Notes mention candidates, only while a surface needs it. See [Performance](../performance/README.md).

## Testing boundary

Pure TypeScript logic is tested next to its source. Component tests cover behavior that the test environment can represent reliably. Real Tauri window behavior, operating-system integration, and visual quality need platform acceptance. See [Testing](../testing/README.md).
