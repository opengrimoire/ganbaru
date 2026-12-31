# Notifications

Status: Implemented in source. Delivery between people and devices shares the pending physical acceptance of [sync](../data/sync.md) and [collaboration](collaboration/README.md).

The notifications list gathers what waits for the person in one place. So an invitation or a mention missed as a system notification is still found later. This document owns what the list holds and when the app posts a system notification for its rows.

The list opens in these ways:

- On desktop, a title bar button opens it. Only the window the app starts with has the button, and the person can hide it like the other title bar controls.
- On Android, the list is a page in the bottom bar.
- On both, the button shows a dot while something is unread.
- Ctrl+Shift+N opens or closes the list, also while the button is hidden.
- On desktop, the tray menu opens it, from an item that reads "Notifications (3)" while three rows are unread.

## The list

- Each row has one short line that says what happened. A second line says what or where, and how long ago. After a channel, page, or direct message that belongs to a project, it names the project in parentheses.
- Standing conditions, such as an unsaved recovery kit, a conflict, or an available update, have no moment of their own. They show the time when this device first listed them.
- A row names a person by their contact name, else by the name they publish to a shared space. So people met through a shared project have a name without being contacts.
- A row about a person or a Chat agent shows their avatar with a small badge. The badge is the avatar of the row's project, or the row's kind when it belongs to no project this device holds, such as an invitation not yet accepted. Any other row shows a tile in its kind's own color.
- Unread rows come first, then newest first.
- Selecting a row marks it as read, closes the list, and opens the place where the person acts on it. Mark all as read reads every row without opening anything.
- Read rows look dimmer than unread ones. The person can hide them, a choice each device remembers.
- Opening a row's system notification reads it too. A message row is read once its message is read in Chat. A Notes mention is read once its page is on screen in the focused window.
- Reading never resolves anything. A row leaves the list when what it names is settled: the invitation is answered, the conflict is resolved, the update is installed.
- Unread messages from one conversation share a row that counts them. Mentions and messages leave after seven days.
- Read state belongs to each device and vault. It does not sync.
- A source that cannot be read shows an error with a retry under the rows of the other sources.

## What is listed

| Kind | Opens |
| --- | --- |
| Invitations received | Settings > Contacts |
| People waiting for approval to join, and offers to take over a shared space (desktop) | Settings > Contacts |
| Contact requests received | Settings > Contacts |
| Chat mentions and direct messages from other people | The message |
| Agent work that needs an answer or a review | The reply thread; a summary of several opens this list |
| An agent that is on and in a channel, whose model its account stopped offering | Settings > Agents |
| Mentions of the person in Notes | The block |
| Sync conflicts, late changes, contested authority, and a recovery kit not saved yet | Settings > Sync |
| A failed automatic backup | Settings > Sync |
| A new version of the app | The install, after the person confirms it; Settings > About in a build that cannot install it |

Linux, Windows, and Android list the same kinds, except the ones only the desktop that shares a space can act on. On Android the app update is listed only in the directly installed release APK, since other builds cannot install it.

## What is not listed

A kind belongs here only when it is rare, still matters hours later, and has a place where the person acts on it. These do not qualify:

- Calendar event, task, Quick note, and Notes date reminders, which repeat all day and lose their meaning once their time passes.
- Focus phase changes, Music, and distraction usage limits, which describe the current moment and show where they happen.
- Sync progress, unreachable devices, and devices on another version, which the devices control shows.
- Provider CLI updates, which arrive almost daily and have the updates indicator in the title bar.

## System notifications

System notifications are separate from the list. Settings > Notifications decides whether they show. It gathers the Chat, Notes, invitation, sync, and Focus switches and the quiet periods. On Android it shows the Chat message, Notes mention, and Focus switches and the quiet periods. Turning a switch off does not remove its kind from the list.

On desktop, some kinds have no system notification of their own: join approvals, ownership offers, contact requests, sync conflicts, recovery kit and anchor items, backup failures, app updates, and agents whose account stopped offering their model. For these, the app posts one when a new unread row appears:

- Once per row on each device, and never for rows that were already there.
- Held during Focus and quiet periods.
- Grouped into one notification when several arrive together. An app update is always on its own, and on Linux a newer version replaces the notification of the older one.
- Rows about another person follow the invitation notification switch. They name nobody unless notification content is allowed.
- Sync, recovery, and backup rows follow a sync switch of each device.
- Agent model rows follow the switch for failed agent work.

On Android, Chat mentions, direct messages, and Notes person mentions post a system notification after a background sync pass finds them, also while the app is closed:

- One per conversation, counting its unread messages, and one per Notes mention.
- They follow the same switches and content settings, and are held during Focus and quiet periods.
- They are never posted for rows the phone already had when it first ran this, or while the app is open.
- They disappear when their row is read on any device.
- Opening one shows the notifications list.

A newer version of the directly installed release APK posts one silent notification, which a newer version replaces. The other kinds have no system notification on Android.
