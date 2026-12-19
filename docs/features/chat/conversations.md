# Chat conversations

This document owns how people and agents talk in Chat: channels, private channels and direct messages, messages, the composer, the timeline, and attachments.

## Organizational vocabulary

- **Group:** the top-level local organizational container.
- **Project:** a durable work area with channels and optional authorized working folders.
- **Channel:** a durable project conversation, beginning with `#general`.
- **Reply thread:** focused discussion attached to one message; AI work assignments run inside reply threads.
- **Provider run:** one bounded execution session linked into a conversation.
- **Private channel** (Partial): a channel of a shared project that only the people it lists read.
- **Direct message** (Partial): a private conversation of a shared project between two of its members.
- **Task discussion** (planned): a conversation attached to one project task.

Provider thread IDs and model names are never conversation or participant identities.

## Navigation and lifecycle

The sidebar shows project channels, personal sections, and search, following the [shared Notes and Chat sidebar design](../notes/pages-and-navigation.md#shared-notes-and-chat-sidebar-design). Channel membership is durable vault data. Personal sections and the last selected channel are device-local presentation state.

Channels and sections can be starred, which lists them first. After that, the sidebar orders them by a custom order, name, last activity, or creation. The global Chat setting picks the order, and a project's Chat settings can override it. The default channel has no fixed position.

### Private channels and direct messages

Private channels and direct messages exist only in a shared project.

- Any project member creates them. A private channel needs permission to manage channels.
- The creator picks any number of active project members. Each joins at no more than their project access and at most Can comment.
- A private channel has no people limit of its own, because its people already sync the project. A start recorded on a phone lists at most 198 people, as many as its one record holds.

A private channel has one or more admins, its founder first:

- An admin makes another person an admin, or takes admin away from anyone but the founder.
- An admin removes people and changes the channel settings from the channel dialog, whose People list marks admins.
- Anyone else can only leave.
- The last admin who could take the channel over names another admin before leaving the channel or the project. They do this in the channel dialog or the project's leave flow.
- With nobody else in the channel, that admin either names a project member, who joins as admin, or deletes the channel. Deleting stops sharing the channel and archives it.
- A channel left with no such admin says in its dialog that nobody can be added or removed.

Direct messages have no admins. A direct message is with exactly one other member. Its id is random, or derives from the start a phone recorded, and names only its creator. Opening it again from either side reaches the same conversation, found by its people.

### Unfinished setup

A private channel or direct message whose founding did not finish stays on the creating device as held. Nobody else sees it. Its rail row offers to finish the setup or to discard it.

- A person whose admission was refused or not yet possible shows as not added. Finishing the setup retries them without asking again.
- The creating desktop also retries an unfinished setup on its own, with a wait that grows after each failure. It stops when the setup settles or when this person may no longer finish it.
- The people waiting for admission are device-local and never replicate.

### Starting from a phone

A phone cannot found a private conversation. Founding signs its charter with the person key and anchors the conversation on the founding device, which must be a desktop ([Collaboration security](../../data/security/collaboration.md)). Instead, the phone records a start in the person's own space: its kind, its people, and a channel's name and topic. The phone writes no conversation rows and lists the start as starting.

Which desktop acts on a start:

1. The start names the desktop that acts first. This is the project anchor when that is a live desktop of the person. Otherwise it is their earliest enrolled live desktop, skipping one that already passed the start on for lacking the person key.
2. A desktop without the person key passes the start on. Any other live desktop that holds the key then acts at once.
3. Any other live desktop of the person that holds the key also acts in two cases. The named one stays silent for three minutes, or a desktop's claim on the start lapses after ten minutes.
4. The start fails for lack of the key only once every live desktop has passed it on.

The acting desktop claims the start, founds the conversation as if it started there, and records the outcome. The conversation reaches the phone through sync. Its ids derive from the start, so the project refuses a second founding. A desktop that sees the founding recorded or bound founds nothing. The always-on server never acts on a start, because it never holds the person key.

What the phone shows:

- A failed start shows its reason with Retry, which asks again, and Discard.
- A waiting start can be discarded too. A desktop that has not claimed it yet then never founds it.
- A founding that completes after a Discard keeps its conversation, which the phone shows like any other.
- A founded start whose conversation has not reached the device shows as created on the computer until it arrives. It offers Retry, which syncs again, and Dismiss.
- With no desktop of the person that could act, the phone says in place that a computer must be added to sync.

Every device of the person drops a start once its conversation reaches the device that asked. A failed or discarded start drops after 30 days, or once that device left.

### What project members see

Project members can see that a private channel or direct message exists, its kind, how many there are, and when each was founded. The project's authorization log binds each one as a child space, so this much is visible. They never see its name, its people, its partner, or its contents.

### Current state

- The channel setup dialog has a private option with a member picker.
- The Channels section of the rail lists private channels with a lock after the project's channels. They never appear in personal sections, channel pickers, or `#` references.
- The Direct messages section lists direct messages and starts a direct message with a project member. Held and not added states show as text.
- A direct message is titled with the other person's name. Its header name switches to another direct message or starts a new one.
- The project may not be shared, or this device may not set a private conversation up. The private option and the direct message start action then say why in place.
- A phone lists its starts with their state.
- The timeline header marks a private or held channel with a lock.
- Private channel rows carry the regular channel row's unread count, failure dot, attention marker, and context menu.

A direct message opens in the Chat timeline. Its composer takes:

- Text, emoji, images, and pasted text attachments.
- Scheduled sends, with the channel composer's repeat rules and list of scheduled messages.
- `#` links to the project's channels, tasks, and Notes pages.
- `@` mentions of its two people.

It has no agents, reply threads, or channel settings. Its messages offer Copy, [reactions](#reactions), and, on the person's own messages, Edit and Delete.

- A scheduled direct message stays on its author's devices until it posts. It posts from the author's device that holds it, and fails visibly when that device can no longer reach the conversation.
- Attachments import into the project's working folder on this device, and the attach button says so where the device has none. They copy into the message like a channel's, homed in the conversation's own space, so their files reach only its two people.
- A direct message whose other person left the project stays readable, with a line saying so in place of its composer. Posting, editing, reacting, and scheduling there are refused.
- A direct message that reaches nobody yet, because it is held or its partner is not added, says so in its header. It also says so above a closed composer, with its rail row's Finish action.
- A partner without comment access sees why the composer is read-only.
- A direct message row counts the other person's messages past its read position. The read position moves once the newest message is in view in a focused window. Scrolling up through older messages keeps it unread.
- Read positions are personal and never leave the person's own devices.

Another member's own Chat membership rows follow from their device once they are admitted.

### Attention and unread state

The rail lists no notifications of its own. Work that waits for the person appears in the [notifications list](../notifications.md).

- Channel rows mark a channel whose work waits for an answer, an approval, or a review, with an accessible label. Working and queued work show no marker.
- A channel row counts unread top-level messages plus new replies in threads the person started or replied in.
- A failure dot shows while the channel holds a failure the person has not seen. Opening the channel clears both.
- When work in another reply thread starts to wait for the person, a polite screen reader announcement names the agent and channel. It follows the same Focus and quiet period deferral as notifications, and the person can turn it off.

### Header, ordering, and archived channels

The header breadcrumb shows the group, project, and channel, whether or not the channel rail is open. The header project navigator searches channels by name or topic across the listed projects, grouped by project.

In the custom order:

- Channels drag among their siblings in the sidebar and the channel picker. Personal sections drag in the sidebar. On touch, a drag starts after a stationary hold, so a swipe still scrolls.
- Dragging a channel onto another section moves it there.
- Starred items stay ahead of the rest.
- Row and section menus move an item up or down for keyboard users.
- Reordering is off while searching.
- Each project keeps its channel order in the vault config. Channels without a saved place follow by name. Section order stays device-local with the sections.

A channel picker control lists archived channels after the active ones, marked as archived and left out of reordering. Pickers opened from a project row follow the same choice. Opening an archived channel shows its readable history.

### Channel dialog

One channel dialog, opened from the sidebar, edits the name, topic, personal section, and members together.

A channel name holds only lowercase letters of any script, marks, numbers, underscores, and dashes. This follows Slack, so agents read and write names without symbols. Each run of spaces, punctuation, or symbols (emoji included) becomes one dash, and apostrophes are dropped. The dialog and the header rename apply this as the user types. A name is unique in its project, ignoring case. The dialog says in place when another channel already holds it.

- The local person is always the first member and cannot be removed in the dialog. Leaving is an action on the channel itself, and the last person cannot leave.
- Members are grouped as People and Agents and added through the shared participant picker, and changes apply on save.
- An added agent takes the channel's access level, which the channel's Agents section sets, as [Channel-centered agent configuration](channel-configuration.md) describes.
- Removing an agent that has active work asks for confirmation and states the impact.

The channel header shows the member count and opens a details panel with the topic and members. There, a person who may manage members can change them and open the channel dialog. A channel never shows an in-feed prompt to add agents.

### Shared projects

A channel in a project shared with other people follows that project's access. Posting and channel notes need comment access. Creating, renaming, archiving, or adding agents needs permission to manage channels.

Messages from other people show your contact name for them, or else the name they published in the project. A name written into the message never counts. An author with no known name shows as an unknown member.

The avatar and name of another person, a mention of them, and a published agent open an identity card like your own. The card names them as this device knows them, with their published name when it differs. It says whether they are a contact and whether they are still in the conversation. It offers a direct message where one can start, and a way to block or unblock the person. An agent's card names whose agent it is.

A shared channel takes people and published agents only. It refuses these: mentioning or adding a local agent that is not published, referencing an execution environment or a channel outside the shared project, and agent instructions. Agent work, scheduled messages, and channel agent access stay on the person's own devices ([Agents and coordination](agents-and-coordination.md)).

A person added to one channel of a shared project, without the project, receives that channel and its timeline with no project row. Removing them from the channel purges it from their devices. Planned: the guest's entry for such a channel. Until then, the channel appears in no project list or search.

### Blocking

[Collaboration](../collaboration/README.md) owns blocking in general. In Chat, your direct message with a blocked person stays listed and readable, marked blocked, with no unread count or notifications. Blocking also:

- Hides what they and their agents post there after the block.
- Replaces the composer with a line that offers Unblock.
- Refuses posting, editing, reacting, and scheduling there on every device.
- Holds your scheduled messages to them until you unblock or cancel them.
- Stops new private conversations with them, and silences their mentions everywhere.

Unblocking shows the hidden messages again. The block boundary uses the creation time the sender claims, so a sender with a wrong clock can place a message before it.

### Archive, deletion, and search

Archive hides a conversation from normal navigation and keeps its messages, links, drafts, and review history. It stops its provider session, interrupting a running turn. Restore returns the conversation to its project.

- Every channel can be archived, `#general` included. A project with no active channel left says so and offers its archive.
- An archived channel can be deleted from the archive after a confirmation, which removes its messages from every device.
- `#general` and channels shared on their own, private channels included, can only stay archived.
- Permanent deletion is explicit and includes a cleanup plan for owned execution resources.

Search uses bounded, paginated reads over active or archived conversations, according to the selected filter. Opening a result restores the conversation and position without loading its complete history.

## Messages and replies

Messages are durable participant-authored records. They can include text, validated attachments, references to tasks, projects, folders, and files, replies, mentions, and provenance for generated or transformed content.

A `#` link names a channel, task, or Notes page of the conversation's project:

- The picker searches the project's open tasks and pages beside its channels.
- A link shows the current title while its target is readable. Otherwise it shows the label it was posted with, marked unavailable.
- Choosing a task opens it in its project, with its detail open. Choosing a page opens it in the project's Notes view.
- Agents read only the label.

Reply threads keep detailed work out of the main channel. A message that mentions a person (including yourself), an agent, or a channel opens its reply thread when posted, with a reply link at once. Folder, file, and environment references alone open none. A provider run started from a reply posts concise state and results to the main timeline. Detailed execution stays inspectable in the linked run.

The reply thread column resizes by pointer or keyboard, and this device keeps its width. On desktop, an open reply thread can move into a workspace tab of its own:

- The tab shows only the thread, at the channel feed's width, and its title names the channel.
- The tab always stays on its thread, and detaches into a window and restores like any tab.
- Closing the thread closes the tab, or turns it into its channel when it is the only tab.

### Channel notes

Channel notes are short facts a channel keeps about how its work goes, such as a style rule or a decision. Any person in the channel can add, edit, or delete one. AI agents cannot write notes. An agent can suggest up to three per run, and a person saves each as suggested, saves it with edited text, or dismisses it. When one device deletes a note while another edits it, the deletion wins.

### Devices and conflicts

All of a person's devices can post and edit. A post written offline syncs when its device reconnects. It takes its place after the messages that device had seen, so it can land above messages another device already read. Two devices can create channels with the same name at once. Both channels stay, and either can be renamed.

Two devices may edit one of these at once: one message, the name or topic of one channel, the wording of one channel note, or one agent's profile. Then one version shows, and Settings > Chat lists the conflict so either version can be kept.

### Editing and deleting

In every kind of conversation, a person can edit or delete only their own messages, from the message's more actions menu. Agent messages and system rows offer neither action.

- Editing loads the message into the composer with its text, links, and attachments. Saving writes a new revision marked edited. The edit starts no agent work, even when the original did.
- Deleting asks for confirmation. Then every device shows a "Message deleted" placeholder in its place. The text, links, and attachments are gone, and a reply thread it opened stays reachable.

### Reactions

In every kind of conversation, a person who can comment reacts to a posted message with an emoji.

- A person adds or removes only their own reactions. Every replica refuses a reaction written in someone else's name.
- Each reaction shows how many people left it and names them by contact name, or else the name they published.
- Reactions reach everyone who can read the conversation.
- A deleted message shows no reactions, and deleting removes the author's own.
- Provider output and scheduled messages take no reactions, since they live on one device until posted.

## Composer

Channels and reply threads share one composer. It supports drafts, attachments, replies, explicit agent mentions, provider interactions, and scheduled sends.

A message can be sent without invoking AI, and plain conversation never silently becomes execution. Typing an agent name without `@` suggests a mention chip on this device only. The text stays prose until the chip is chosen, and nothing runs until Send.

A long paste becomes a text attachment instead of message text, and a paste over the attachment limit is refused. The composer removes pasted invisible direction and zero-width characters with a notice and leaves the rest unchanged.

### Scheduled sends

A scheduled send can repeat daily, on weekdays, weekly, on chosen days, or every few hours. A repeating occurrence that its device missed is skipped, not sent late.

The list of scheduled messages shows each one as it will post, with send now, copy, edit, and cancel actions. Editing loads the whole message, time, and repeat rule into the composer in place of the draft. Saving replaces it on every device. Editing is refused while the message is being sent or after it was sent.

### Formatting

Formatting follows Slack. A text selection shows a floating toolbar for bold, italic, strikethrough, numbered and bulleted lists, quotes, inline code, and code blocks. Each also has Slack's shortcut, listed in Settings > Shortcuts. Messages are stored as Markdown, so lists, quotes, and code blocks use its line syntax. The toolbar has no underline, because Markdown has none. Touch selections and the Android shell keep the platform selection menu instead of the toolbar.

### Replies to active work

A reply sent to a thread with active work waits as a pending input of that work. Enter queues it and Mod+Enter steers it. When no work is active, Enter sends as usual.

- Steer reaches the agent's current turn while it works. On work not yet working, or waiting for the user, steer queues instead, and the reply says so.
- Queue waits until the current turn ends. Then the work continues with the queued replies in order, including one that reaches the executing device through sync after the turn ended.
- Work that was cancelled or failed keeps its queued replies pending.
- A scheduled message cannot choose either mode.
- The author can edit or cancel a reply until a run receives it. An edit or cancel that arrives after delivery is refused as already delivered.
- A waiting reply shows only in the queue. When a run receives it, it enters the thread after everything already there, with the time it was received.
- A cancelled reply never enters the thread. A reply still waiting on work that failed or was cancelled shows where it was posted.
- A reply that started its own work cannot be edited, and cancelling it stops that work.

A queue attached to the thread composer lists the replies that still wait, failed to reach the run, or changed after the run received them:

- A waiting reply can be steered into the current turn, removed, held, resumed, or moved by drag or keyboard.
- A held reply keeps its place and is never delivered until it resumes. Delivery takes the first reply that is not held. Hold and order sync to every device.
- Editing a waiting reply replaces the draft until the edit is saved or discarded, without attachments, references, or scheduling.

### Work status in the thread

- While work runs, a card above the thread composer summarizes the agent's latest structured plan until every step is done. It shows the steps done and the step in progress.
- Each working run ends its activity in the thread with its own Stop working control. The stop shortcut and `/stop` also reach it. So a reply can always be sent while work runs.
- A post has no folder control and chooses a model only through `/model`. Work runs in the folder and on the model the channel resolves, as [Channel-centered agent configuration](channel-configuration.md) describes.
- The reply thread names the working folder of its newest run only when that run's project has more than one active working folder. When no folder applies, it says the run has no folder.
- An agent's context usage shows in its identity card within the run's activity, and provider limits show in `/status`. Both come from that run's provider session. A phone that reads the run from the executing desktop shows the context usage its turn reports.

### Slash commands

Slash commands are discoverable actions, not an alternate security model. They can change presentation, select an interaction mode, or start a typed application action. They cannot bypass project, folder, provider, or confirmation boundaries.

- The composer lists workspace commands only from command folders that resolve inside the workspace, so a repository link cannot point elsewhere. User-level command folders may link anywhere.
- In channels and threads, `/` offers the app commands that apply there (schedule, attach images, stop work, status) with the agent provider's commands. `$` offers the provider's skills.
- Both insert text into the message. Provider actions that act on a session directly, such as compacting it, are not offered there.

When a message looks actionable but lacks an authorized target or a clear objective, Chat keeps it as conversation or asks for clarification. It never guesses a working folder or broadens authority.

## Timeline

The timeline combines organizational messages with normalized run events in canonical order. It has stable anchors and enough provenance to show who requested work, which provider executed it, what authority applied, and what it produced. Live changes reread only the rows that changed, so older history a reader scrolled to stays loaded.

Channel messages and replies render the same safe Markdown as provider output. Mentions and references stay interactive inside it. A channel link shows the channel's current name. A link whose channel is not on this device shows its posted name as unavailable.

Routine low-level provider events can fold after settlement, but errors, interactive requests, decisions, file changes, checkpoints, and final results stay easy to find. Folding never deletes history. Long tool output loads in full only when opened. Until then, a marked shortened preview shows, with the newest output for commands.

## Attachments

Ganbaru copies images and bounded text context into managed vault storage. The record keeps display metadata and its owning conversation or message. External absolute paths are never portable attachment identity.

Unsupported, oversized, missing, or unsafe files fail explicitly. Previewing an attachment does not grant the provider access. A run receives an attachment only when its typed request and authorization include it.

- A free-form answer to a provider question can carry images and pasted text attachments. These reach the agent as references it reads through its thread. An answer in a thread without a working folder on this device cannot attach.
- A device without local execution, such as a phone, attaches only to the project's primary working folder.
- Agent work accepts a message's attachments from any folder of the project it runs in, so work in another folder still receives them.
- An image whose file has not synced yet shows its name, and opening it reads it again.

## Responsive behavior

Desktop and mobile use the same conversation model. On narrow screens, channel navigation temporarily replaces the conversation instead of covering it. Android Back unwinds navigation, reply, request, and composer layers before leaving Chat.
