# UI foundations

Status: Implemented. This document owns the shared look and behavior of panels, menus, dialogs, rows, fields, and form controls. Feature docs describe what a panel contains. This document describes how every panel is built, and it records each deliberate exception with its reason.

## Why

One set of tokens and primitives keeps the app feeling like one product. A single change then reaches every panel, and small drifts in radii, shadows, text sizes, and hover rules cannot add up. Database collection panels are the reference design.

## Where it lives

- `apps/client/src/ui-foundations.css` defines the tokens and Tailwind utilities below.
- `apps/client/src/lib/components/ui/` holds the shared components: `Checkbox`, `Switch`, `SwitchField`, `Select`, `SearchField`, `MaskedCodeInput`, `ConfirmDialog`, `ActionToast`, `Notice`, `Loading`, and the tooltip host.
- `components/ui/floating-width.ts` mirrors the width utilities for positioning code.

## Surfaces

| Utility | Use |
| --- | --- |
| `surface-floating` | Menus, popovers, pickers, hover cards, and nonmodal panels |
| `surface-dialog` | Modal dialogs and large windows such as Settings |
| `surface-content` | A tab's content surface; with overflow clipping, its content always stays inside the edge |
| `surface-content-edge` | The edge alone, over a content surface painted by sibling elements (Chat) |
| `surface-backdrop` | The dimmed layer behind a modal dialog |
| `surface-floating-body` | The inset between a floating surface and its rows |

### Shape and color

- Every floating surface and dialog shares one radius, one thin border, and one barely visible shadow. Do not add `shadow-lg`, `shadow-xl`, rings, or other radii.
- Exception: the title bar's right-click menus and their submenus use `surface-floating-square`. They are rectangular like a native window frame menu, which sets them apart from app panels.
- Rows and fields use the concentric item radius (`rounded-floating-item`), so inner corners follow the panel corner.
- Floating surfaces use the `popover` color, and dialogs use the `card` color. Do not add `dark:` background overrides, because themes own those colors.
- A dialog that asks a question is answered by the buttons of its footer. Every other dialog closes with a small button in its top corner, and has a footer only when it holds an action. A footer has no divider above it.

### Sheets

- Fullscreen and sheet variants on narrow layouts may drop the radius and border where they touch the screen edge. Bottom sheets round their top corners with `rounded-t-sheet`.
- A phone surface that opens as a sheet uses `ui/BottomSheet`. It owns the backdrop, Android Back, Escape, keyboard insets, and drag down to close.
- The sheet backdrop (`--sheet-backdrop`) is lighter than the dialog backdrop, because a sheet leaves most of the screen in view.
- Only a draggable sheet shows a grabber, through `ui/SheetGrabber`.
- Sheet rows use the note text size and a 3rem touch height, because a phone sheet is read at arm's length.
- A nested choice, such as Move to folder, replaces the sheet's contents under a back title. Desktop menus expand the same choice inline.
- A sheet never gets shorter while it is open, so it does not move under the finger.
- A surface may set `setSheetSurface` so its sheets paint with its own colors. A Quick note does this with its note color.

### Window shell

- The `sidebar` color frames the app (title bar and window edge), and each tab paints one `cal-bg` content surface.
- A tab's toolbar row sits on that surface at `--toolbar-h`, with no fill or bottom border. The header reads as the top of the page, not as a separate band.
- Docked desktop explorers (Notes and Chat) belong to the frame. They take the `sidebar` color, run the full tab height, and collapse to a rail through the `explorer-dock` utilities.
- Tabs without an explorer, such as Calendar and Projects task views, are one content surface. Sheet and mobile explorers keep the content surface color.
- The content surface edge is a hairline border just inside its box, not a shadow ring. A border snaps to whole device pixels at fractional display scales; a shadow ring does not.
- The active tab is a plain `card` fill with no outline or shadow.
- The edge uses fixed values, not an editable token.

### Phone chrome

- On phones, the top bar and every tab's action row place icon buttons on one column grid (`--mobile-chrome-column`, `--mobile-chrome-inset`). Action row icons then stack under the top bar icons.
- The project picture and the tab count in the top bar are a little larger than the line icons below them, and stay shorter than the address between them.
- Each action row button keeps the whole column as its touch target and paints its pressed fill through the `mobile-chrome-button` utility, with no resting circle.
- A lone icon in such a button renders at `--mobile-chrome-icon-size`, so every action row reads at one scale.

### Confirmation, focus, and keyboard

- Confirmations go through `requestConfirmation`, which renders `ConfirmDialog`. Never use `window.confirm`; `pnpm -w run check` rejects it.
- Closing a panel or dialog returns focus through `captureFocusReturn`. Focus returns to the opener only when the opener had keyboard focus. Otherwise it returns to the dialog that contained the opener, or nowhere.
- A pointer-opened panel must not leave a focused trigger, or a focused control in a hidden panel, that Space or Enter would activate later.
- A modal panel that hosts its own controls, such as Quick notes, owns the keyboard through `activateIsolatingKeyboardLayer`. App and view shortcuts stay inactive while it is open. Shell shortcuts such as close, zoom, theme, and the panel toggles still work.
- Dialogs whose keys all belong to them use `activateModalKeyboardLayer`.

## Rows and text

- `menu-item` is the actionable row. It carries the row height, padding, radius, icon size, hover, focus, and disabled styling. `menu-item-destructive` marks a row that removes data.
- `menu-separator` divides groups, and `menu-label` titles a group.
- `row-text-action` is a quiet text action at the end of a list row (Accept, Decline, Unblock). `row-text-action-primary` marks the suggested one.
- `panel-heading` titles a group of rows inside a Settings section.
- Page section dividers are a whole pixel `bg-border/50` line, only between sections. A half pixel line fades out at the 15px root size.
- A background highlight marks only the pointer, keyboard focus, and the row whose submenu is open. The current choice shows a trailing check, never a persistent background.
- Menus that keep DOM focus elsewhere, such as an editor, mark the keyboard-active row with `data-highlighted`.
- Panel text uses `text-panel`. Secondary text uses `text-panel-detail`. Avoid ad hoc rem sizes inside panels.
- Inside collection panels, mark a two-line row with `data-collection-row-two-line`, because those panels pin rows to one line otherwise.
- Touch layouts raise the row height to a 44px target through `--panel-row-height`. Do not add separate mobile row heights.

## Fields and controls

- `field` styles a text input, a textarea, or a wrapper that holds a borderless `field-bare` input with icons. Fields are transparent with a thin border.
- `aria-invalid="true"` on the input marks an error border that stays while focused.
- A one-line field is `--panel-row-height` tall, and standalone controls beside it (buttons, `Select` triggers, swatches, icon buttons) use `--control-height`. The two values are equal, so fields and controls line up and follow the font scale.
- Do not give fields or controls fixed heights like `h-7` or `h-9`. Dense inline editors inside an existing row, such as Notes timeline bars, are the exception.
- Text entry never shows a focus contour, ring, border change, or fill, because the caret is enough. Buttons, checkboxes, and switches keep the keyboard focus outline.
- Checkboxes use `ui/Checkbox`. Use `indeterminate` for partly selected parents.
- Fields that take a pasted secret code (pairing codes, server setup codes, recovery kits) use `ui/MaskedCodeInput`. A pasted code shows only its scheme and its first and last four characters. Typed text stays visible.
- On and off settings use `ui/Switch` or `ui/SwitchField`, with the `compact` size inside floating panels.
- A switch that saves quickly stays enabled while saving and ignores repeated presses, so it does not flash.
- Choices from a list use `ui/Select`, never a native `<select>`, so menus match the rest of the app.

## Unavailable controls

- `control-unavailable` marks a control whose behavior is not implemented yet. The control keeps its final appearance, shows the not-allowed cursor, carries `aria-disabled="true"`, and has no activation handler.
- It never dims, badges, or explains. [Contacts and invitations](../features/collaboration/README.md) records why.
- Do not use `disabled` or muted colors for this purpose, so unavailable controls stay distinct from controls disabled by state.
- `menu-item`, `field`, and `Select` (through its `unavailable` prop) keep their normal colors and hover for such controls.
- An implemented action that cannot run here, such as inviting people from a phone, uses `ui/UnavailableAction` instead. It dims, stays focusable, and gives its reason in a tooltip, or on a tap on a phone. An action never does nothing without a reason.
- A `Select` option that cannot be chosen yet, such as a planned language, follows the same rule through its `unavailableReason`.

## Notices

- Failures and limiting conditions use `ui/Notice`: a muted icon and plain text, with retry, copy, and other actions as quiet trailing controls.
- Notices never use destructive colors, tinted boxes, or primary buttons. A recoverable failure should not be louder than the content it replaces, and destructive color is for actions that remove data.
- The notice sits where the failed content would have been:
  - `inline` inside the row, panel, or banner that owns it.
  - `fill` centered in a failed view or pane.
  - `floating` only when a dialog or panel with no host surface failed to open. It always offers a close button.
- Retry shows a check only when the retried work succeeds. A handler that reports its own errors resolves `false`.
- Copy is hidden when the message is fixed text with no detail worth sharing.
- `tone="warning"` is for conditions that limit a feature without being a failure, such as an unavailable provider.
- An action that waits for a setting or another step points at it with the `attention-flash` utility, not a notice or dialog.

## Loading

- Pending content inside a surface whose purpose is already clear never shows visible "Loading" text.
- Prefer a purpose-built skeleton where the layout is known, such as Notes pages. Otherwise use `ui/Loading`, which waits briefly before it appears so fast loads never flash.
- A dialog that reads its content shows once that content is ready, so nothing moves in after it opens. The wait is short and bounded. After the limit, the dialog shows with loaders in the missing places.
- `ui/Loading` uses `rows` inside lists, menus, and pickers, `fill` for a pending view or pane, and `inline` inside a line of text.
- A standalone status line, such as a connection check, uses `inline` with `showLabel` and a specific label. A `fill` pane with nothing else to explain it does the same.
- A pending button keeps its label, shows a spinner in place of its icon, and sets `aria-busy`.

## Widths

- Floating surfaces use `w-floating-sm` (compact action menus), `w-floating` (settings and option panels), or `w-floating-lg` (searchable lists, editors, and two-part rows). The viewport caps each width.
- Content that really needs another width, such as a calendar grid or an editor, may use its own.

## Placement and dismissal

- A floating surface stays inside the visible viewport. Panels positioned by script use the shared anchored helpers, and panels placed by CSS use `keepInViewport`.
- `keepInViewport` makes the panel the containing block for fixed descendants, so nested fixed pickers portal out.
- The build moves every hand-written `:hover` rule behind `@media (hover: hover)`, because touch screens keep `:hover` on the last tapped element. On touch, a trigger highlights only through open, active, or focus states.
- The workspace content area is one stacking layer below the shell. Floating panels inside a tab never paint above shell overlays (Quick notes, Music, title bar menus, Settings), whatever their `z-index`.
- Confirmation dialogs portal to the body on the topmost modal layer, so they paint above the surface that asked for them.
- A menu that closes on scroll uses `trackOutsideScroll`, so only a scroll by the person closes it. Hiding the soft keyboard also scrolls the page, and the menu that a tap opened must stay open. Such a menu takes its final place at once through `placeSelectPopover`, so the leaving keyboard reveals it.
- A second press on the trigger of an open surface only closes it.
- A full-screen backdrop closes on `click`, not on `pointerdown`. Otherwise the following click lands on the trigger and reopens the surface.

## Scrolling

- Every scrollable panel body fades the edge that has more content beyond it with `scrollEdgeFadeAction`.
- The fade is a mask. Put it on an inner scroll element, never on the bordered surface.
- On desktop, a scroll container takes its scrolling and horizontal padding from `scroll-gutter-px-*`, so the content does not narrow or move when the scrollbar appears.
- The mobile shell shows no scrollbars. `installMobileScrollFades` applies the fade to every vertical scroll container; use `data-mobile-scroll-fade` for containers styled in a component stylesheet.
- The Calendar opts out with `data-mobile-scroll-fade-off`, so the fade does not mask the time grid.

## Hover submenus

- In a menu, a hovered row opens its submenu after `SUBMENU_OPEN_DELAY_MS`. It closes `SUBMENU_CLOSE_DELAY_MS` after the pointer leaves both, unless the pointer aims at it within `SUBMENU_AIM_TOLERANCES`. Every hover surface uses these shared constants; do not add per-panel hover delays.
- Cascading pickers (the Projects, Notes, and Chat navigators) switch to a hovered row immediately, or after the close delay while the pointer aims at the open side panel.
- Only the first panel of a cascading picker carries search and the order button. It searches what its view navigates to: notes in Notes, channels in Chat, and projects elsewhere.
- Settings flyouts keep their side panel open until dismissed and switch rows with the same aim rule.
- Breadcrumb triggers open their navigator on hover after the open delay and switch between sibling triggers at once. A click, or a press or keystroke inside the panel, pins it.
- Touch pointers never open on hover.
- The parent row keeps `aria-expanded="true"` and its highlight while the submenu is open. Opening one submenu closes its siblings.
- ArrowRight or Enter opens a submenu. ArrowLeft or Escape returns to the parent row.
- `MenuSubmenu` (in `components/ui/`) implements these rules for a menu row. A surface whose keyboard layer stops keys forwards them through `utils/menu-submenu.ts`.

## Sortable lists

- Lists reordered in place, such as Project settings statuses and tags, use `createSortableDrag` from a grip handle. The grip also moves rows with the arrow keys.
- Lists whose moves wait on an asynchronous store write keep native drag, since a commit after the settle would jump.
- Sidebar and picker custom orders use `createSidebarOrderDrag`. It drags the whole row with a mouse or pen, or after a stationary touch hold, so a swipe still scrolls.
- `createSidebarOrderDrag` updates the store synchronously before the save, so the settle never jumps.
- Row menus offer the keyboard alternative through `MoveStepMenuItems`.
- On touch, releasing a held row in place opens the row actions. The click after a drop never opens the row.

## Deliberate exceptions

- The Calendar event panel family keeps its own shape, color, and shadow. This covers the event panel, recurrence, notifications, and description editor surfaces.
- A lifted sortable row takes the popover color and a stronger shadow, so it reads as picked up above its list.
- Tooltips use an inverted palette so they read as transient hints, not panels.
- Calendar-colored pickers (icon picker, event and quick note color pickers) keep the Calendar background to match the surface that opens them. They share the radius and shadow.
- The phone tag sheet and new tag dialog of Quick notes also keep the Calendar background, since tag colors need the neutral surface the notes sit on.
- The settings panels opened from the Projects, Notes, and Chat toolbars keep their own section order and layout inside shared chrome.
- Quick notes tags are created and renamed in a chip-shaped input instead of a bordered `field`, so the tag row keeps its height.
- Phone sidebar explorers (Notes, Chat) use dense 2.5rem pill rows below the touch row height, so a long list fits on screen. Row actions open from a long press in a bottom sheet. The first row of the sidebar, its toolbar or its first heading, centers on the action row of the view beside it, and toolbar icons use the same columns and size as that row. The two then read as one surface while the drawer moves.
- The Quick notes editor's formatting panel and floating dictation pill paint with the note color, so they read as part of the note.

New exceptions need a product reason recorded here.
