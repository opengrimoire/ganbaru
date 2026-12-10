# Workspace tabs

Status: Partial. Tabs that follow navigation, the search tab, reordering, persistence, shortcuts, closed-tab history, opening places in a new tab, split view, and moving tabs between windows from their menu are implemented on desktop, and phones show the same tabs in their bottom bar. The search tab and opening places in a new tab are desktop only for now; phones add a tab of a chosen kind. Moving between kinds inside one tab is planned.

## Model

Tabs work like browser tabs: one kind of tab shows any place, as a browser tab shows any page, with no levels or locks, because separate tab types made one place reachable several ways and none matched how a browser tab behaves. A tab's location is Calendar, a project and the view open in it, or a place Notes or Chat shows on its own, such as a page outside every project or the full explorers. A page or channel of a project opens inside that project's Notes or Chat view, which is added to the project first when it has none and the person may add it, so every tab inside a project shows that project; Chat notifications and the Projects header's Chat button land there too.

Currently a tab still keeps to the kind it shows (Calendar, Projects, Notes, or Chat): going to another kind from inside a tab, such as from a Calendar event to its project, switches to a tab of that kind or opens one, because tabs have no Back to return with. The intended end state lets a tab move between kinds in place once tabs keep a history.

Tabs follow navigation: moving around inside a tab updates where it points, and the tab restores that place when it is selected again. A Chat reply thread opened in a tab of its own is the one exception, since the thread is all that tab shows: going elsewhere from it opens another tab. Picking a place in the search tab focuses a tab that already shows it instead of adding a duplicate. A new tab opens only on explicit intent (the +, Ctrl+T, or an "Open in new tab" gesture), so ordinary navigation never multiplies tabs.

On a project, project view, note, or Chat channel row, a middle click or Ctrl+click opens it in a new tab behind the current one, and adding Shift brings the new tab to the front. Row menus that have one also offer "Open in new tab". A background open always adds a tab, even when another already shows the place, and several from the same tab line up in the order they were opened, as in a browser.

Each tab shows one icon and one name. A tab inside a project shows the project's icon and name, whatever view, page, or channel it shows; Calendar and tabs outside a project show the icon and name of what they show. Tooltips, the search tab, and screen readers still give the full name, such as the note or channel with its project. Names and icons stay current across renames. The same place can be open in several tabs when the user asks for it.

A fresh vault opens with Calendar only. Closing the last tab of a window closes that window, and in the last window open it asks to close the app, the same confirmation as closing the window, so the app is never left without a tab.

Tabs, their order, the active tab, and the recently closed list persist per device, per vault, and per window. They are device-local interface state, not vault data, because another device may have a different window size and different working context.

## Title bar

The + after the last tab, or Ctrl+T, adds a search tab at once: a tab that is also a search field, with a wider panel of results below it. Before anything is typed it lists the places used most, then the kinds, then the open tabs when the strip cannot show them all, and digits 1 to 9 pick those rows. Typing searches every project, group, Notes folder and page, and Chat channel at any depth, with words in any order and accents ignored; places used often and recently rank first. Enter opens the highlighted place in the search tab's slot, and arrows, Page Up, and Page Down move the highlight. Tab or Right arrow searches inside a place that holds others, with a breadcrumb in the field, and Shift+Tab or Backspace at the start leaves it; Escape clears the text, then closes the search tab. After the results, the typed text can create a project at the top or in the searched group, or a note in the searched project, folder, or page. When nothing matches, no row is highlighted, so Enter after a typo creates nothing. The search runs in Rust against an index kept current as places change, so it stays fast with large vaults. Closed tabs come back with Ctrl+Shift+T or the tab menu. Pressing a tab opens it, so a dragged tab is the one shown. The dragged tab itself follows the pointer along the bar and the others slide aside as it passes them; past the last tab it pushes the + ahead of it through the empty bar. Pulled off the bar, or up to the controls at its end, it floats under the pointer until dropped, and the window shows its next tab meanwhile, as it does while the tab is dragged out of the window. Bringing it back onto the bar, or cancelling the drag, puts it back in front.

Tabs size like browser tabs: each has the same fixed width and all of them shrink evenly only when the bar runs out of room, dropping the inactive close button, then the label, as they narrow. Only when they no longer fit at their narrowest does the strip show just the active tab, with the search tab listing every tab. The compact tabs setting shows icons only at any size, and a strip of empty title bar stays free for moving the window.

A tab's context menu closes it, reopens a closed tab, offers [split view](#split-view), and moves it into a new window.

## Split view

On desktop, two tabs can show together in one window, as in a browser split view, for working with two places without a second window. The context menu of another tab opens it beside the active tab, replacing the tab shown there, and the active tab's menu opens a new tab of a chosen kind beside it. Selecting either tab shows both; the one last clicked or focused is the focused pane, which takes keyboard shortcuts and the active tab's place, while the other reads as shown but unfocused in the strip. The two tabs sit next to each other in the strip, joined into one piece, in the order the view shows them, and move together.

A split tab's menu arranges the split: unsplit both tabs, close either view, show the panes side by side or stacked, and swap their positions. Dragging or keyboard-moving the divider resizes the panes, and double-clicking it or pressing Enter shares the space equally. When a window is too small for the chosen orientation, the panes show the other way, and when neither fits, only the focused tab shows; turning a split is offered only when the panes fit the other way. Each split keeps its orientation and sizes with the window's tabs.

Two Notes tabs can show side by side, each pane with its own open note, previews, and explorer state; the window remembers only the first pane's note for its next launch. Two Calendar tabs can too, each with its own dates, view, zoom, and open event, and a change saved in either shows in both; only the first pane's view and zoom are remembered for the next launch, and Music assignment inspection opens in the focused Calendar, else the first. Two Chat tabs can as well, each with its own channel, thread, reply thread, composer draft, rail, and inspector, and a change in either shows in both; only the first pane's channel, thread, and working folder are remembered. Two Projects tabs can as well, each with its own open view, sidebar, and task list, and Notes or a Calendar hosted in a project view can sit beside a tab of its kind; only the first pane's choices are remembered. Each pane follows its own open project, so Notes, Chat, and Projects tabs on different projects can sit side by side. Closing a split tab or moving it to another window ends its split, and phones show each tab on its own.

## Windows

On desktop, windows are equal, as in a browser: each holds its own tabs of any kind, opens new ones, and can move a tab into a new window while it has another tab left. Like browser tabs, a tab dragged onto another window's tab strip moves there at once, before it is dropped: it opens in that window in the slot it would take, with the other tabs sliding aside, and the window it left shows its next tab. A window's last tab can move this way too; its window leaves the screen at once and closes when the drag ends (the window that runs app-wide work hides instead). A tab pulled down off the title bar, or dropped outside every window, opens in a new window at that point where the window manager allows it. A tab carries its place when it moves, and pending edits are saved first so the new window shows them. Every window of a vault shares one recently closed list, which also takes the tabs of a closed window. Closing a window while others stay open closes just that window, and closing the last one asks to close the app; windows still open when the app quits reopen with their tabs on the next launch. Raising the app, for example with a second launch, brings forward a window already on screen.

The window the app starts with also hosts app-wide work such as schedulers, update checks, and Music playback. Closing it while other windows stay open hides it so that work keeps running, and it returns with fresh tabs when the app needs it again, for example to open a notification. Every window has the Music panel and title bar Music controls, but YouTube and in-app video show only in this window; elsewhere the panel offers to bring it forward.

## Phone

The bottom bar, or the rail on larger windows, shows the first four tabs and a tabs button marked with an add sign while every tab fits, or with the number of tabs past the bar. When the active tab sits past them it takes the last slot, so the bar always shows where the user is. Holding a bar tab lifts it to reorder the bar by dragging, while a tap switches to it. The tabs button toggles a panel above the bar, without a backdrop, that switches, reorders by drag, and closes tabs, leaving stepwise moves and closing other tabs to desktop; a New tab row opens a second level listing the tab kinds, so the panel stays short. Phones have no recently closed list, which suits desktop windows more than a thumb-sized panel. The only tab has no close there, because a phone app is left with Back, not closed. Android Back first returns to the first tab, then leaves the app from it.

## Shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl+T | Open a search tab |
| Ctrl+W | Close the active tab |
| Ctrl+Shift+T | Reopen the most recently closed tab |
| Ctrl+Shift+W | Close the app |
| Ctrl+Tab, Ctrl+Shift+Tab | Next or previous tab |
| Ctrl+PageDown, Ctrl+PageUp | Next or previous tab |
| Alt+1 to Alt+8 | Select a tab by position |
| Alt+9 | Select the last tab |

Ctrl+Shift+T follows the browser convention for reopening a tab, so the theme picker uses Ctrl+Shift+O.
