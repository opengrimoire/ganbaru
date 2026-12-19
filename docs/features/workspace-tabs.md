# Workspace tabs

Workspace tabs work like browser tabs: one kind of tab shows any place, and the address field takes the tab anywhere.

Status: Partial. Desktop implements tabs with an address field, new tabs, reordering, groups, pinning, persistence, shortcuts, closed-tab history, opening places in a new tab, split view, and moving tabs between windows. Phones show the same tabs through a browser-style top bar and tab switcher. Opening places in a new tab with a gesture is desktop only for now.

## Model

Tabs have no levels or locks. Separate tab types made one place reachable several ways, and none of them behaved like a browser tab.

A tab's location is one of these:

- Calendar.
- A project and the view open in it.
- A Notes page or Chat channel that opens on its own: it has no project on this device, or its project lacks that view and the person may not add it.

Any other page or channel of a project opens inside that project's Notes or Chat view. When the project has no such view and the person may add it, the app adds the view first. So every tab inside a project shows that project. Chat notifications and the Chat button in the Projects header land there too.

Tabs follow navigation. The address field and every link take the current tab to the new place, whatever it showed before. Selecting the tab again restores that place. Tabs keep no history yet, so there is no Back to the earlier place.

A new tab opens only on explicit intent: the +, Ctrl+T, or an "Open in new tab" gesture. Ordinary navigation never multiplies tabs. On a project, project view, note, or Chat channel row:

- A middle click or Ctrl+click opens it in a new tab behind the current one.
- Adding Shift brings the new tab to the front.
- Row menus that have it offer "Open in new tab".

A background open always adds a tab, even when another tab already shows the place. Several background opens from one tab line up in the order they were opened. The same place can be open in several tabs when the user asks for it.

Each tab shows one icon and one name. The name is the place it shows, such as the page or channel. A tab inside a project shows the project's picture; Calendar and tabs outside a project show the icon of their place. Tooltips, the address field, and screen readers give the full name, such as the note with its project. Names, icons, and pictures stay current across renames.

A fresh vault opens with Calendar only. Closing the last tab of a window closes that window. In the last open window, it asks to close the app with the same confirmation as closing the window, so the app is never left without a tab.

Tabs, their order, the active tab, and the recently closed list persist per device, per vault, and per window. They are device-local interface state, not vault data, because another device can have a different window size and working context.

## Title bar

The + and Ctrl+T add a tab titled "New tab" with an empty page and the address field open on it. Ctrl+T places it after the active tab, and the + places it last. In a vault with no projects and nothing shared by others, they open the [first projects](projects/README.md#first-project) dialog instead. An unfilled new tab stays, and selecting it opens the field again.

F6 opens the address field on the current tab. The field works like a browser address bar:

- Before anything is typed, it lists nothing, except the open tabs when the strip cannot show them all.
- Typing searches every concrete place: Calendar, project views, Notes pages and databases, and Chat channels at any depth.
- Words match in any order, and accents are ignored. Places used often and recently rank first.
- Results never name a kind or land on a bare project. Each result shows the place's name and its route through groups and projects, with the matched words highlighted.
- The search uses an index that stays current as places change, so it stays fast in large vaults.
- The top result completes the typed text inline. Tab or Right arrow at the end takes the completion.
- Enter opens the highlighted place in the tab, and Up and Down move the highlight.
- Escape clears the text, then closes the field.
- When nothing matches, no row is highlighted, so Enter after a typo does nothing.

Ctrl+Shift+T or the tab menu reopens closed tabs. Dragging a tab along the bar reorders it, and pressing a tab selects it. While a tab is pulled off the bar, the window shows its next tab. A drop moves the tab as described in [Windows](#windows). Bringing it back onto the bar, or cancelling the drag, puts it back in front.

Tabs size like browser tabs: equal widths that shrink evenly only when the bar runs out of room. As they narrow, they drop the inactive close button, then the label. When they no longer fit at their narrowest, the strip shows only the active tab, and the address field lists every tab. The compact tabs setting shows icons only. A strip of empty title bar always stays free for moving the window.

The user can drag the icons between the tabs and the window controls to reorder them. Right-clicking the bar lists the icons that can be hidden, in the same order. The order and hidden icons persist per device, and a hidden icon keeps its place for when it shows again. The window controls and the overflow menu stay fixed at the end.

A tab's context menu follows a browser's: a new tab to the right, add to a new or existing group or remove from one, [split view](#split-view), move into a new window, reload, duplicate, pin, close the tab, the other tabs, or the tabs to its right, and reopen a closed tab. Grouped tabs sit together behind a colored, named group chip. The chip menu renames, recolors, ungroups, or closes the group. Pinned tabs stay at the start of the strip, outside every group.

## Split view

On desktop, two tabs can show together in one window, as in a browser split view. Another tab's context menu opens it beside the active tab and replaces the tab shown there. The active tab's menu opens a new tab beside it. Selecting either tab shows both. The pane last clicked or focused takes keyboard shortcuts and the active tab's place, and the strip shows the other tab as unfocused. The two tabs sit joined in the strip, in the order of the view, and move together.

A split tab's menu unsplits, closes either view, switches between side by side and stacked, and swaps the panes. Dragging or keyboard-moving the divider resizes the panes. Double-click or Enter on the divider shares the space equally. When a window is too small for the chosen orientation, the panes show the other way. When neither way fits, only the focused tab shows. The menu offers the other orientation only when the panes fit that way. Each split keeps its orientation and sizes with the window's tabs.

Any two places can sit side by side, including the same place twice. Each pane keeps its own state:

- Its open project and view.
- Its open note, with previews and explorer.
- Its channel, with threads, composer draft, rail, and inspector.
- Its Calendar dates, view, zoom, and open event.

A change saved in either pane shows in both. For the next launch, the window remembers only the first pane's choices, such as its note, channel, and Calendar view and zoom. Music assignment inspection opens in the focused Calendar pane, otherwise in the first. Closing a split tab or moving it to another window ends its split. Phones show each tab on its own.

## Windows

On desktop, all windows are equal, as in a browser. Each window holds its own tabs and opens new ones. A window can move a tab into a new window while it has another tab left.

- A tab dragged onto another window's tab strip moves there at once, before the drop, into the slot it would take. The window it left shows its next tab.
- A window's last tab can move this way too. Its window leaves the screen at once and closes when the drag ends; the window that runs app-wide work hides instead.
- A tab pulled off the title bar, or dropped outside every window, opens in a new window at that point where the window manager allows it.
- A moved tab carries its place. The app saves pending edits first, so the new window shows them.

All windows of a vault share one recently closed list, which also takes the tabs of a closed window. Closing a window while others stay open closes only that window. Closing the last one asks to close the app. Windows still open when the app quits reopen with their tabs on the next launch. Raising the app, for example with a second launch, brings forward a window already on screen.

The window the app starts with also hosts app-wide work, such as schedulers, update checks, and Music playback. Closing it while other windows stay open hides it, so that work keeps running. It returns with fresh tabs when the app needs it again, for example to open a notification. Every window has the Music panel and the title bar Music controls. YouTube and in-app video show only in the starting window, and the panel in other windows offers to bring it forward.

## Phone

On phones, the tabs live in the Projects page of the [bottom bar](../platforms/android/experience.md) and work like a mobile browser. No tab shows Calendar, and the address field does not list it, because the bottom bar's Calendar is its only place. A link to Calendar opens that page.

One top bar holds the open view's project switcher, an address pill with the active tab's name and the same search as desktop, and the open tab count.

The tab count, or a swipe to the left, opens the tab switcher: a drawer from the right with a grid of tab cards. It switches and closes tabs, filters them, shows a Groups view, and selects several tabs to group or close. It starts with a + that adds a tab, or a group in the Groups view. Its ⋮ menu holds new tab group, select tabs, close all tabs, and help. Android Back leaves the switcher.

A card previews its tab's page as it was last on screen, and a group's card previews its tabs. Preview images stay on this device across app restarts, until the tab closes or a week passes since the last copy. A tab without a preview shows its icon.

Holding a card lifts it. Dropped beside a card, it moves there. Dropped onto a card, it groups with it, or joins the group when that card is a group. A new group gets a name and color at once. A group shows as one card that opens its tabs in a sheet. The sheet adds a tab, renames, recolors, ungroups, or closes the group, and takes out or closes several of its tabs.

Closing every tab leaves a new tab, as a phone browser does. Phones have no recently closed list.

Android Back first closes the open layer, such as the tab switcher, a sheet, or a dialog. With no layer open in Projects, Back returns to the first tab, then shows Calendar. From Calendar, Back leaves the app.

## Shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl+T | Open a new tab after the active one |
| F6 | Open the address field on the active tab |
| Ctrl+W | Close the active tab |
| Ctrl+Shift+T | Reopen the most recently closed tab |
| Ctrl+Shift+W | Close the app |
| Ctrl+Tab, Ctrl+Shift+Tab | Next or previous tab |
| Ctrl+PageDown, Ctrl+PageUp | Next or previous tab |
| Alt+1 to Alt+8 | Select a tab by position |
| Alt+9 | Select the last tab |
| Ctrl+Shift+Q | Open or close Quick notes |
| Ctrl+Shift+N | Open or close notifications |
| Ctrl+Shift+M | Open or close the Music panel |

The theme picker uses Ctrl+Shift+O, because Ctrl+Shift+T follows the browser convention for reopening a tab.
