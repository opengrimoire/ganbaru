# UI foundations

Status: Implemented. This document owns the shared look and behavior of panels, menus, dialogs, rows, fields, and form controls. Feature docs describe what a panel contains. This document describes how every panel is built, and it records each deliberate exception with its reason.

## Why

One set of tokens and primitives keeps the app feeling like one product. A single change then reaches every panel, and small drifts in radii, shadows, text sizes, input styles, and hover rules cannot add up. Database collection panels are the reference design.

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
| `surface-content-edge` | The edge alone, laid over a content surface whose content is painted by sibling elements (Chat) |
| `surface-backdrop` | The dimmed layer behind a modal dialog |
| `surface-floating-body` | The inset between a floating surface and its rows |

### Shape and color

- Every floating surface and dialog shares one radius, one thin border, and one barely visible shadow. Do not add `shadow-lg`, `shadow-xl`, rings, or other radii next to them.
- The title bar's right-click menus and their submenus are the exception. They use `surface-floating-square` and are rectangular, like the native context menu of a window frame, which sets them apart from the app's own panels.
- Rows and fields use the concentric item radius (`rounded-floating-item`), so inner corners follow the panel corner.
- Floating surfaces use the `popover` color, and dialogs use the `card` color. Do not add `dark:` background overrides, because themes own those colors.

### Sheets

- Fullscreen and sheet variants on narrow or mobile layouts may drop the radius and border where they touch the screen edge.
- Bottom sheets round their top corners with the sheet radius (`rounded-t-sheet`). It is slightly larger than the floating radius because a sheet spans the screen width.
- A phone surface that opens as a sheet uses `ui/BottomSheet`. It owns the backdrop, Android Back, Escape, keyboard insets, and drag down on its top edge to close.
- The sheet slides up from the screen edge and back down while its lighter backdrop (`--sheet-backdrop`) fades. The backdrop is lighter because a sheet leaves most of the screen in view.
- Only a draggable sheet shows a grabber: the shared `ui/SheetGrabber` row above its header.
- A sheet spans the full screen width. Its rows use the note text size, a 3rem touch height, and the phone note text side margin, because a phone sheet is read at arm's length, not as a compact desktop menu.
- A nested choice, such as Move to folder, replaces the sheet's contents under a back title. It never expands between the rows. Desktop menus expand the same choice inline.
- A sheet never gets shorter while it is open, so a change of contents does not move it under the finger.
- A surface may set `setSheetSurface` so the sheets it opens paint with its own colors. A Quick note does this with its note color.

### Window shell

- The window shell has two layers. The `sidebar` color frames the app (title bar and window edge), and each tab paints one `cal-bg` content surface.
- A tab's toolbar row sits on that surface at `--toolbar-h`, with no fill or bottom border of its own. The header therefore reads as the top of the page, not as a separate band.
- Docked desktop explorers (Notes and Chat, inside a project or on their own) belong to the frame. They take the `sidebar` color and its accent for rows and run the full height of the tab. The `cal-bg` surface with its own toolbar sits beside them.
- Docked explorers collapse to a narrow rail through the shared `explorer-dock` utilities. These clip fixed-width content instead of reflowing it, so both move identically.
- Tabs without an explorer, such as Calendar and Projects task views, are one content surface. Sheet and mobile explorers keep the content surface color.
- The content surface carries a hairline edge derived from the frame color. It is always a border just inside its box, so every tab's edge sits on the same pixels. A border snaps to whole device pixels, while a shadow ring changes thickness with its position at fractional display scales.
- The active title bar tab adds a barely visible lift. The edge and the lift use fixed values, not editable tokens.

### Phone chrome

- On phones, the top bar and every tab's action row place icon buttons on one column grid. Each column is `--mobile-chrome-column` wide, with no gap and a `--mobile-chrome-inset` edge inset. The leading column centers under the top bar context switcher.
- Action row icons therefore stack under the top bar icons and do not read as a separate toolbar.
- Each button keeps the whole column as its touch target. It paints its pressed and open fill as a round `--mobile-chrome-highlight` shape through the shared `mobile-chrome-button` utility. Like the top bar buttons, it paints no resting circle.
- A lone icon in such a button renders at `--mobile-chrome-icon-size`, whatever its markup asks for. This is the size of the Quick notes and Music header icons, so every action row reads at one scale.

### Confirmation, focus, and keyboard

- Confirmations go through `requestConfirmation`, which renders `ConfirmDialog` with Enter to confirm and Escape or Android back to cancel.
- Never use `window.confirm`. `pnpm -w run check` rejects it in frontend source.
- Closing a panel or dialog returns focus through `captureFocusReturn`. Focus returns to the opener only when the opener had keyboard focus. Otherwise it returns to the dialog that contained the opener, or nowhere.
- A pointer-opened panel must not leave a focused trigger, or a focused control inside a hidden panel, that Space or Enter would activate later.
- A modal panel that hosts its own controls, such as Quick notes, owns the keyboard through `activateIsolatingKeyboardLayer`. It sees keys before the app.
- While such a panel is open, window-wide app shortcuts (tab switching, Settings) and view shortcuts gated by workspace pane focus stay inactive. Shell shortcuts such as close, zoom, theme, and the panel toggles still work.
- Dialogs whose keys all belong to them use `activateModalKeyboardLayer` instead.

## Rows and text

- `menu-item` is the actionable row. It carries the panel row height, padding, gap, radius, icon size, hover, keyboard focus, and disabled styling. `menu-item-destructive` marks a row that removes data.
- `menu-separator` divides groups, and `menu-label` titles a group.
- `row-text-action` is a quiet text action at the end of a list row (Accept, Decline, Unblock). `row-text-action-primary` marks the suggested one. It takes `--control-height`, so it follows the font scale and meets the touch target. It highlights on keyboard focus like `menu-item`.
- `panel-heading` titles a group of rows inside a Settings section and follows the text size setting.
- Page section dividers, such as those between Settings sections, are a whole pixel `bg-border/50` line. Place them only between sections, never above the first. A line scaled to half a pixel fades out when the 15px root size puts it between device pixels.
- A background highlight marks only the pointer, keyboard focus, and the row whose submenu is open (`aria-expanded="true"`). The current choice shows a trailing check, never a persistent background.
- Menus that keep DOM focus elsewhere, such as an editor, mark the keyboard-active row with `data-highlighted`.
- Panel text uses `text-panel`, which the surface sets. Secondary text (descriptions, shortcuts, counts, group labels) uses `text-panel-detail`. Avoid ad hoc rem sizes inside panels.
- A row with a secondary line, such as a title above its location, grows past the row height. Mark it with `data-collection-row-two-line` inside collection panels, which otherwise pin rows to one line.
- Touch layouts raise the row height to a 44px target through `--panel-row-height`. Do not add separate mobile row heights.

## Fields and controls

- `field` styles a text input, a textarea, or a wrapper that holds a borderless `field-bare` input with icons. Fields are transparent with a thin border.
- `aria-invalid="true"` on the input marks an error border that stays while focused.
- A one-line field is exactly `--panel-row-height` tall. Do not give fields fixed heights like `h-9`, so they line up with the controls beside or below them. Dense inline editors that must fit inside an existing row, such as Notes timeline bars, are the exception.
- Standalone controls beside fields or body text take their height from `--control-height`. These include buttons, `Select` triggers, color swatches, and icon buttons in settings rows.
- `--control-height` equals `--panel-row-height` everywhere, so controls and fields share one height that follows the font scale and the touch target. Do not give such controls fixed heights like `h-7`, which drift from the fields next to them.
- Text entry never shows a focus contour, ring, border change, or fill, because the caret is enough. The global keyboard focus outline excludes text entry for the same reason. Buttons, checkboxes, and switches keep the keyboard focus outline.
- Checkboxes use `ui/Checkbox`, a native input drawn with theme tokens. Use `indeterminate` for partly selected parents. Wrap it in a `<label>` with visible text when the label is visible.
- Fields that take a pasted secret code (pairing codes, server setup codes, recovery kits) use `ui/MaskedCodeInput`. A pasted code shows only its scheme and its first and last four characters. The user can check it against its source without the whole secret on screen. Typed text stays visible so the user can check it character by character.
- On and off settings use `ui/Switch` or `ui/SwitchField`. Inside floating panels the switch uses its `compact` size so it sits within the panel row.
- A switch that saves quickly stays enabled while saving and ignores repeated presses instead, so the cursor and colors do not flash.
- Choices from a list use `ui/Select`, never a native `<select>`, so menus match the rest of the app.

## Unavailable controls

- `control-unavailable` marks a control whose behavior is not implemented yet. The control keeps its final appearance, shows the not-allowed cursor, carries `aria-disabled="true"`, and has no activation handler.
- It never dims, badges, or explains. [Contacts and invitations](../features/collaboration/README.md) records why.
- Do not use `disabled` or muted colors for this purpose. Unavailable controls must stay distinguishable from controls that are disabled by state.
- `menu-item`, `field`, and `Select` (through its `unavailable` prop) keep their normal colors and hover for such controls.

## Notices

- Failures and limiting conditions use `ui/Notice`: a muted icon and plain foreground text, with retry, copy, and any extra actions as quiet trailing controls.
- Notices never use destructive colors, tinted boxes, or primary buttons. A failure the user can recover from should not be louder than the content it replaces. Destructive color stays reserved for actions that remove data.
- The notice sits where the failed content would have been:
  - `inline` inside the row, panel, or banner that owns it.
  - `fill` centered in a failed view or pane.
  - `floating` as a small centered surface, only when a dialog or panel with no host surface failed to open. A floating notice always offers a close button so the user can back out.
- Retry turns while the retried work is pending and shows a check when it succeeds. A handler that reports its own errors resolves `false`, so a failed attempt never shows the check.
- Copy shows a check when the message reaches the clipboard. Copy is hidden when the message is fixed text with no detail worth sharing.
- `tone="warning"` tints the icon for conditions that limit a feature without being a failure, such as an unavailable provider.
- An action that waits for a setting or another step points at it with the `attention-flash` utility, not a notice or dialog. The element that needs attention flashes the selection color twice, and each new attempt replays it.

## Loading

- Pending content inside a surface whose purpose is already clear never shows visible "Loading" text.
- Prefer a purpose-built skeleton where the layout is known, such as Notes pages and database views. Otherwise use `ui/Loading`. It waits briefly before it appears, so fast loads never flash, and it announces what is loading only to assistive technology.
- `ui/Loading` uses `rows` inside lists, menus, and pickers, `fill` for a pending view or pane, and `inline` inside a line of text or a value slot.
- A standalone status line, such as a connection check among settings, uses `inline` with `showLabel` and a specific label ("Checking browser extension"). A bare spinner there does not say what is happening. A `fill` pane with no heading or content shape to explain it, such as a starting camera view, does the same.
- A button whose action is pending keeps its label, shows a spinner in place of its icon (or before the label), and sets `aria-busy`.

## Widths

- Floating surfaces use `w-floating-sm` (compact action menus), `w-floating` (settings and option panels), or `w-floating-lg` (searchable lists, editors, and two-part rows). The viewport caps each width.
- Content that really needs another width, such as a calendar grid or an editor, may use its own.

## Placement and dismissal

- A floating surface stays inside the visible viewport. Panels positioned by script use the shared anchored helpers.
- Panels placed by CSS beside their trigger use `keepInViewport`. It slides them back only as far as a narrow screen requires. Its `translate` makes the panel the containing block for fixed descendants, so nested fixed pickers portal out.
- Touch screens keep `:hover` on the last tapped element. The build therefore moves every hand-written `:hover` rule behind `@media (hover: hover)`, as Tailwind's `hover:` already is.
- On touch, a trigger shows its highlight only through open, active, or keyboard focus states, so it clears as soon as its surface closes.
- The workspace content area is one stacking layer below the shell. Floating panels inside a tab, such as the Calendar event panel, never paint above shell overlays (Quick notes, Music, title bar menus, Settings), whatever their `z-index`.
- Surfaces portaled to the body keep their own order above both layers. Workspace dialogs still dim the title bar frame.
- Confirmation dialogs portal to the body on the topmost modal layer, so a confirmation always paints above the modal or panel that asked for it.
- A second press on the trigger of an open surface only closes it. Outside-press handlers count the trigger as inside.
- A full-screen backdrop closes on `click`, not on `pointerdown`. A touch that closes on press lets the following click land on the trigger and reopen the surface.

## Scrolling

- Every scrollable panel body fades the edge that has more content beyond it with `scrollEdgeFadeAction`. Each fade is as long as the distance left to scroll toward its edge, up to its full size. It therefore eases in and out with the scroll position.
- The fade is a mask. Put it on an inner scroll element, never on the bordered surface, or the border and background fade too.
- On desktop, a scrollbar should not narrow the content beside it. A scroll container takes its horizontal padding from `scroll-gutter-px-*`. This counts the scrollbar toward the right padding while the content overflows. It keeps the track at that same inset from the top and bottom edges, so the thumb never starts in a corner.
- The mobile shell shows no scrollbars and reserves no space for them. Only the edge fade signals vertical overflow.
- `installMobileScrollFades` applies the fade to every vertical scroll container: `overflow-y-auto`, `overflow-y-scroll`, `overflow-auto`, or `data-mobile-scroll-fade` for containers styled in a component stylesheet. It leaves text entry, floating surfaces, dialogs, and containers that attach their own fade alone.
- On mobile, the bottom fade is twice the desktop size, and the top fade keeps the desktop size.
- The Calendar opts out of the fade (`data-mobile-scroll-fade-off`) so the fade does not mask the time grid. Its scrollbars stay hidden like the rest.

## Hover submenus

- In a menu, a hovered row opens its submenu after `SUBMENU_OPEN_DELAY_MS`. A hover-opened submenu closes `SUBMENU_CLOSE_DELAY_MS` after the pointer leaves both, unless the pointer aims at it within `SUBMENU_AIM_TOLERANCES`.
- Cascading pickers (the Projects, Notes, and Chat navigators) switch to a hovered row immediately. While the pointer aims at the open side panel within `SUBMENU_AIM_TOLERANCES`, they switch after `SUBMENU_CLOSE_DELAY_MS`.
- A side panel closes `SUBMENU_CLOSE_DELAY_MS` after the pointer leaves its row, bridge, and panel. Re-entering any of them cancels the close.
- Only the first panel of a cascading picker carries search and the order button, side by side. Side panels have neither, so the panel footer keeps only creation actions.
- The first panel searches what its view navigates to: notes in Notes, channels in Chat, and projects elsewhere.
- Settings flyouts keep their side panel open until dismissed and switch rows with the same aim rule.
- Breadcrumb triggers that open a navigator on hover wait `SUBMENU_OPEN_DELAY_MS`. While open, they switch between sibling triggers at once. They close `SUBMENU_CLOSE_DELAY_MS` after the pointer leaves both the triggers and the panel.
- A click on a breadcrumb trigger, or a press or keystroke inside the panel, pins it until dismissed. Touch pointers never open on hover.
- The parent row keeps `aria-expanded="true"` and its highlight while the submenu is open. Opening one submenu closes its siblings.
- ArrowRight or Enter opens a submenu from the keyboard. ArrowLeft or Escape returns to the parent row.
- `MenuSubmenu` (in `components/ui/`) implements these rules for a menu row. A press inside its panel pins it, and it holds pickers as well as rows. A surface whose keyboard layer stops keys before they reach elements forwards them to it through `utils/menu-submenu.ts`.

## Sortable lists

- Lists reordered in place use `createSortableDrag` from a grip handle. Examples are Project settings statuses, priorities, tags, custom fields, and options.
- The dragged row lifts and follows the pointer, and its siblings slide aside. The move commits once the row settles, with no landing flash.
- Escape or leaving the window returns the row to its slot. The grip keeps arrow key moves.
- Lists whose moves wait on an asynchronous store write keep native drag, since a commit after the settle would jump.
- Sidebar and picker custom orders use the same drag through `createSidebarOrderDrag`. It drags the whole row with a mouse or pen, or after a stationary touch hold, so a swipe still scrolls.
- `createSidebarOrderDrag` updates the store synchronously before the save, so the settle never jumps. A new move waits for the previous save.
- Row menus offer the keyboard alternative through `MoveStepMenuItems`.
- A touch hold lifts the row. Releasing it in place opens the row actions, and moving it drags the row. The system long-press context menu stays closed.
- The app swallows the click that follows a drop, so releasing a lifted row never also opens it.

## Deliberate exceptions

- The Calendar event panel family keeps its own shape, color, and shadow. This covers the event panel, recurrence, notifications, and description editor surfaces.
- A lifted sortable row takes the popover color and a stronger shadow while it follows the pointer, so it reads as picked up above its list.
- Tooltips use an inverted palette so they read as transient hints, not panels.
- Calendar-colored pickers (icon picker, event and quick note color pickers) keep the Calendar background so they match the surface that opens them. They share the radius and shadow.
- The phone tag sheet and new tag dialog of Quick notes also keep the Calendar background, since tag colors need the neutral surface the notes sit on.
- The settings panels opened from the Projects, Notes, and Chat toolbars keep their own section order and layout inside shared chrome.
- Quick notes tags are created and renamed in place. The input takes the chip's shape and grows with its name instead of using a bordered `field`, so the tag row keeps its height.
- Phone sidebar explorers (Notes, Chat) use dense 2.5rem pill rows below the touch row height, like a phone file tree, so a long list fits on screen. A row's actions open from a long press in a bottom sheet, not from a row button.
- The Quick notes editor's formatting panel paints with the note color, like the sheets the phone editor opens, so it reads as part of the note it formats.

New exceptions need a product reason recorded here.
