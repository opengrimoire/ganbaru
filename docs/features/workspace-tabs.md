# Workspace tabs

Workspace tabs work like browser tabs: one kind of tab shows any place, and the address field takes the tab anywhere.

Status: Partial. Desktop implements tabs with an address field, new tabs, reordering, groups, pinning, persistence, shortcuts, closed-tab history, opening places in a new tab, split view, and moving tabs between windows. Phones show the same tabs through a browser-style top bar and tab switcher. Opening places in a new tab with a gesture is desktop only for now.

## Model

Tabs have no levels or locks. Separate tab types made one place reachable several ways, and none of them behaved like a browser tab.

A tab's location is one of these:

- Calendar.
- A project and the view open in it.
- A Notes page or Chat channel that opens on its own: it has no project on this device, or its project lacks that view and the person may not add it.

Any other page or channel of a project opens inside that project's Notes or Chat view. When the project has no such view and the person may add it, the app adds the view first. So every tab inside a project shows that project.

Tabs follow navigation. The address field and every link take the current tab to the new place. Tabs keep no history yet, so there is no Back to the earlier place.

A new tab opens only on explicit intent: the +, Ctrl+T, or an "Open in new tab" gesture. Ordinary navigation never multiplies tabs. On the row or header breadcrumb of a project, project view, note, or Chat channel:

- A middle click or Ctrl+click opens it in a new tab behind the current one.
- Adding Shift brings the new tab to the front.
- Row menus that have it offer "Open in new tab".

A background open always adds a tab, even when another tab already shows the place.

Each tab shows one icon and one name. The name is the place it shows, such as the page or channel. A channel shows as "#name". A tab inside a project shows the project's picture. Tooltips, the address field, and screen readers give the full name, such as the note with its project.

A fresh vault opens with Calendar only. Closing the last tab of a window closes that window. In the last open window, it asks to close the app, so the app is never left without a tab.

Tabs, their order, the active tab, and the recently closed list persist per device, per vault, and per window. They are device-local interface state, not vault data, because another device can have a different window size and working context.

## Title bar

The + and Ctrl+T add a tab titled "New tab" with the address field open on it. Ctrl+T places it after the active tab, and the + places it last. In a vault with no projects and nothing shared by others, they open the [first projects](projects/README.md#first-project) dialog instead.

F6 opens the address field on the current tab. The field works like a browser address bar:

- Before anything is typed, it lists the places last opened from the search, newest first. No row is highlighted, so Enter does nothing until the user picks one.
- Typing searches every concrete place: Calendar, project views, Notes pages and databases, and Chat channels at any depth. It lists the 10 best matches.
- Words match in any order, and accents are ignored. Notes without a title match the name the app shows for them, such as "Untitled". Channels match with or without the "#" before their name, and "#" alone lists them. Places used often and recently rank first.
- Each result starts with its project's picture. A place outside a project, such as Calendar, shows its icon.
- Each result shows the place's name, then its route from the group down to the place itself, such as "Work / Launch / Notes / Interview plan". A route that does not fit ends with an ellipsis. Results never land on a bare project.
- A word that no name contains matches names with a small typo: a wrong, missing, extra, or swapped letter. The first letter must be right. Words under four letters and words with a number accept no typo.
- The top result completes the typed text inline.
- When nothing matches, no row is highlighted, so Enter does nothing.

Ctrl+Shift+T or the tab menu reopens closed tabs. Dragging a tab along the bar reorders it. Dragging it off the bar moves it as described in [Windows](#windows).

Tabs size like browser tabs: equal widths that shrink evenly only when the bar runs out of room. There is no least width, so the bar always shows every tab. A narrower tab cuts off more of its name, and then of its icon. A tab that shows the address field keeps the same width as the others. A pinned or compact tab widens to show the field. Pinned tabs and group labels shrink only after the other tabs have no width left. An opened tab grows into the strip, and a closed tab disappears at once while the others ease into its room. The highlight changes at once. The content changes in one step when the new place is read, and the earlier content stays until then. A place that takes longer than a brief moment shows its loading state instead. After the user closes a tab with the mouse, the other tabs keep their width until the pointer leaves the bar. The next close button then stays under the pointer. A name that does not fit fades out at its end instead of leaving the tab. The compact tabs setting shows icons only. A strip of empty title bar always stays free for moving the window.

The user can reorder the icons between the tabs and the window controls, and hide them from the bar's context menu. The order and hidden icons persist per device.

A tab's context menu follows a browser's: a new tab to the right, groups, [split view](#split-view), move into a new window, reload, duplicate, pin, close the tab, the other tabs, or the tabs to its right, and reopen a closed tab. Pinned tabs stay at the start of the strip, outside every group.

## Tab groups

Grouped tabs sit together after a label with the group's name and color. On desktop, one line in that color runs under the label and every tab of the group, including a new tab. While the user drags a tab of the group, the line follows the edge of that tab.

On desktop, a group works like a browser tab group:

- Click the label to collapse or expand the group. A collapsed group shows only its label, and tab shortcuts skip its tabs. The active tab always shows, so a group expands when one of its tabs opens.
- Drag the label to move the whole group along the bar. It never lands inside another group or among the pinned tabs. Dropped on another window's tab strip, it moves there whole. Dropped off the bar or outside every window, it opens in a new window, unless it holds every tab of its window.
- Right-click the label to open the group menu. The menu renames the group and offers every color of the event palette. It also adds a new tab to the group, moves the group to a new window, closes it, or ungroups its tabs.
- Drag a tab to any position in a group to add it, including the end. Drag it past the group to take it out. A tab passes a collapsed group without joining it. The only tab of a group moves the whole group, with its label and line, along the bar.

## Split view

On desktop, two tabs can show together in one window, as in a browser split view. Another tab's context menu opens it beside the active tab. The active tab's menu opens a new tab beside it. Selecting either tab shows both. The pane last focused takes keyboard shortcuts. The two tabs sit joined in the strip and move together.

A split tab's menu unsplits, closes either view, switches between side by side and stacked, and swaps the panes. The divider resizes the panes. When a window is too small for the chosen orientation, the panes show the other way. When neither way fits, only the focused tab shows. Each split keeps its orientation and sizes with the window's tabs.

Any two places can sit side by side, including the same place twice. Each pane keeps its own state, such as its open note, Chat channel and draft, or Calendar dates and view. A change saved in either pane shows in both. For the next launch, the window remembers only the first pane's choices. Closing a split tab or moving it to another window ends its split. Phones show each tab on its own.

## Windows

On desktop, all windows are equal, as in a browser. Each window holds its own tabs and opens new ones.

- A tab dragged onto another window's tab strip moves there.
- A tab group dropped on another window's tab strip moves there with all its tabs. A window without room for all of them does not take it.
- A window's last tab can move this way too. Its window closes, or hides when it is the starting window.
- A tab dropped outside every window opens in a new window at that point, where the window manager allows it.
- A moved tab carries its place. The app saves pending edits first, so the new window shows them.

All windows of a vault share one recently closed list, which also takes the tabs of a closed window. Closing the last window asks to close the app. Windows still open when the app quits reopen with their tabs on the next launch.

The window the app starts with also hosts app-wide work, such as schedulers, update checks, and Music playback. Closing it while other windows stay open hides it, so that work keeps running. Every window has the Music panel and the title bar Music controls. In-app video shows only in the starting window.

## Phone

On phones, the tabs live in the Projects page of the [bottom bar](../platforms/android/experience.md) and work like a mobile browser. No tab shows Calendar, because the bottom bar's Calendar is its only place. A link to Calendar opens that page.

One top bar holds the open view's project switcher, an address pill with the same search as desktop, and the open tab count.

While the user edits the address, the results fill a solid page that hides the view. Each result takes two lines beside its picture: the name, then the route. A button in the pill clears the typed text.

The tab count, or a swipe to the left, opens the tab switcher: a drawer with a grid of tab cards. It switches and closes tabs, shows a Groups view, and selects several tabs to group or close. Android Back leaves the switcher.

A card shows its project's avatar and the tab's name. The switcher's filter follows the matching rules of the search. It also finds a tab by its project, its tab group, or Notes and Chat.

A card previews its tab's page as it was last on screen. Preview images stay on this device until the tab closes or a week passes without a new copy. A tab without a preview shows its icon.

Holding a card lifts it. Dropped beside a card, it moves there. Dropped onto a card, it groups with it or joins that group. A group shows as one card that opens its tabs in a sheet. The sheet adds a tab, renames, recolors, ungroups, or closes the group, and takes out or closes its tabs.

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
