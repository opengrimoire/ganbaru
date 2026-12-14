# Workspace tabs

Status: Partial. Browser-style tabs with an address field, new tabs, reordering, groups, pinning, persistence, shortcuts, closed-tab history, opening places in a new tab, split view, and moving tabs between windows are implemented on desktop, and phones show the same tabs through a browser-style top bar and tab switcher. Opening places in a new tab with a gesture is desktop only for now.

## Model

Tabs work like browser tabs: one kind of tab shows any place, as a browser tab shows any page, with no levels or locks, because separate tab types made one place reachable several ways and none matched how a browser tab behaves. A tab's location is Calendar, Quick notes, Music, a project and the view open in it, or a page or channel that Notes or Chat shows on its own: one with no project on this device, or whose project lacks that view and the person may not add it. Any other page or channel of a project opens inside that project's Notes or Chat view, which is added to the project first when it has none and the person may add it, so every tab inside a project shows that project; Chat notifications and the Projects header's Chat button land there too.

Tabs follow navigation: the address field and every link take the tab they are used in to the new place, whatever it showed before, such as from a Calendar event to its project, and the tab restores that place when it is selected again. Tabs keep no history yet, so there is no Back to the earlier place. A new tab opens only on explicit intent (the +, Ctrl+T, or an "Open in new tab" gesture), so ordinary navigation never multiplies tabs.

On a project, project view, note, or Chat channel row, a middle click or Ctrl+click opens it in a new tab behind the current one, and adding Shift brings the new tab to the front. Row menus that have one also offer "Open in new tab". A background open always adds a tab, even when another already shows the place, and several from the same tab line up in the order they were opened, as in a browser.

Each tab shows one icon and one name. A tab is named after the place it shows, such as the page or channel, and shows its project's picture when it is inside a project; Calendar, Quick notes, Music, and tabs outside a project show the icon of what they show. Tooltips, the address field, and screen readers still give the full name, such as the note or channel with its project. Names, icons, and pictures stay current across renames. The same place can be open in several tabs when the user asks for it.

A fresh vault opens with Calendar only. Closing the last tab of a window closes that window, and in the last window open it asks to close the app, the same confirmation as closing the window, so the app is never left without a tab.

Tabs, their order, the active tab, and the recently closed list persist per device, per vault, and per window. They are device-local interface state, not vault data, because another device may have a different window size and different working context.

## Title bar

The + and Ctrl+T add a real tab titled "New tab" with an empty page and the address field open on it, as in a browser. Ctrl+T places it after the active tab; the + at the end of the strip places it last. In a vault with no projects and nothing shared by others, where a new tab would find nothing, they open the [first projects](projects/README.md#first-project) dialog instead. Leaving a new tab unfilled keeps it, and selecting it again opens the field again. F6 opens the address field on the current tab to send it somewhere else. Before anything is typed the field lists nothing, except the open tabs when the strip cannot show them all. Typing searches every concrete place (Calendar, Quick notes, Music, project views, Notes pages and databases, and Chat channels at any depth) with words in any order and accents ignored; places used often and recently rank first. Results never name a kind or land on a bare project: each shows the place's name and, below it, its route through groups and projects, with the matched words highlighted. The top result completes the typed text inline, as an address bar does: Tab or Right arrow at the end takes the completion, Enter opens the highlighted place in the tab, and Up and Down move the highlight. Escape clears the text, then closes the field. When nothing matches, no row is highlighted, so Enter after a typo does nothing. The search runs in Rust against an index kept current as places change, so it stays fast with large vaults. Closed tabs come back with Ctrl+Shift+T or the tab menu. Pressing a tab opens it, so a dragged tab is the one shown. The dragged tab itself follows the pointer along the bar and the others slide aside as it passes them; past the last tab it pushes the + ahead of it through the empty bar. Pulled off the bar, or up to the controls at its end, it floats under the pointer until dropped, and the window shows its next tab meanwhile, as it does while the tab is dragged out of the window. Bringing it back onto the bar, or cancelling the drag, puts it back in front.

Tabs size like browser tabs: each has the same fixed width and all of them shrink evenly only when the bar runs out of room, dropping the inactive close button, then the label, as they narrow. Only when they no longer fit at their narrowest does the strip show just the active tab, with the address field listing every tab. The compact tabs setting shows icons only at any size, and a strip of empty title bar stays free for moving the window.

The icons between the tabs and the window controls can be dragged along the bar to reorder them, and right-clicking the bar lists the ones that can be hidden in that same order. The order and the hidden icons are kept per device, and hidden icons keep their place for when they show again. The window controls, and the menu that takes the icons a narrow window has no room for, stay fixed at the end.

A tab's context menu follows a browser's: a new tab to the right, adding the tab to a new or existing group or removing it from one, [split view](#split-view), moving it into a new window, reload, duplicate, pin, closing it, other tabs, or the tabs to its right, and reopening a closed tab. Grouped tabs sit together behind a colored, named group chip whose menu renames, recolors, ungroups, or closes the group. Pinned tabs keep to the start of the strip, outside every group.

## Split view

On desktop, two tabs can show together in one window, as in a browser split view, for working with two places without a second window. The context menu of another tab opens it beside the active tab, replacing the tab shown there, and the active tab's menu opens a new tab beside it. Selecting either tab shows both; the one last clicked or focused is the focused pane, which takes keyboard shortcuts and the active tab's place, while the other reads as shown but unfocused in the strip. The two tabs sit next to each other in the strip, joined into one piece, in the order the view shows them, and move together.

A split tab's menu arranges the split: unsplit both tabs, close either view, show the panes side by side or stacked, and swap their positions. Dragging or keyboard-moving the divider resizes the panes, and double-clicking it or pressing Enter shares the space equally. When a window is too small for the chosen orientation, the panes show the other way, and when neither fits, only the focused tab shows; turning a split is offered only when the panes fit the other way. Each split keeps its orientation and sizes with the window's tabs.

Any two places can sit side by side, including two views of one project, two projects, or the same place twice. Each pane keeps its own state: its open project and view, its open note with previews and explorer, its channel with threads, composer draft, rail, and inspector, or its Calendar dates, view, zoom, and open event. A change saved in either pane shows in both. For the next launch the window remembers only the first pane's choices, such as its note, channel, and Calendar view and zoom, and Music assignment inspection opens in the focused Calendar, else the first. Closing a split tab or moving it to another window ends its split, and phones show each tab on its own.

## Windows

On desktop, windows are equal, as in a browser: each holds its own tabs, opens new ones, and can move a tab into a new window while it has another tab left. Like browser tabs, a tab dragged onto another window's tab strip moves there at once, before it is dropped: it opens in that window in the slot it would take, with the other tabs sliding aside, and the window it left shows its next tab. A window's last tab can move this way too; its window leaves the screen at once and closes when the drag ends (the window that runs app-wide work hides instead). A tab pulled down off the title bar, or dropped outside every window, opens in a new window at that point where the window manager allows it. A tab carries its place when it moves, and pending edits are saved first so the new window shows them. Every window of a vault shares one recently closed list, which also takes the tabs of a closed window. Closing a window while others stay open closes just that window, and closing the last one asks to close the app; windows still open when the app quits reopen with their tabs on the next launch. Raising the app, for example with a second launch, brings forward a window already on screen.

The window the app starts with also hosts app-wide work such as schedulers, update checks, and Music playback. Closing it while other windows stay open hides it so that work keeps running, and it returns with fresh tabs when the app needs it again, for example to open a notification. Every window has the Music panel and title bar Music controls, but YouTube and in-app video show only in this window; elsewhere the panel offers to bring it forward.

## Quick notes and Music

On desktop, Quick notes and Music each open as a modal from the title bar or as a tab from the address field, for keeping them beside other work. While a window has a tab of one, its title bar button and shortcut go to that tab instead of opening the modal, so the same thing never shows twice. In a tab, Escape never closes the panel and the app shortcuts keep working; the panel's own keys act only while its pane is focused.

## Phone

On phones the tabs live in the Projects page of the [bottom bar](../platforms/android/experience.md) and work like a mobile browser. No tab shows Calendar, Quick notes, or Music there and the address field does not list them, because each has its own place in the bar; a link to one opens that page. One top bar holds the open view's project switcher, the address pill, which shows the active tab's name and opens the same search as desktop, and a square with the number of open tabs. The tab count opens the tab switcher, a full-screen grid of tab cards that switches and closes tabs, with a filter field, a Groups view, and a selection mode to group or close several tabs at once. A card previews its tab's page as it was last on screen, and a group's card previews its tabs; the images stay on this device, across app restarts, until the tab closes or a week passes since its page was last copied, and a tab without one shows its icon. Holding a card lifts it: dropped beside a card it moves there, and dropped onto one it groups with it, or joins it when the card is a group. A group made there is named and colored at once, and shows as one card that opens its tabs in a sheet, where a tab can be added and the group renamed, recolored, ungrouped, or closed, and several of its tabs taken out or closed. The switcher starts with a + that adds a tab, or a group in the Groups view, and Android Back leaves it; its ⋮ menu holds the tab actions (new tab group, select tabs, close all tabs) and help. Closing every tab leaves a new tab, as a phone browser does. Phones have no recently closed list. Android Back first returns to the first tab, then shows Calendar, and leaves the app from Calendar.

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

Ctrl+Shift+T follows the browser convention for reopening a tab, so the theme picker uses Ctrl+Shift+O.
