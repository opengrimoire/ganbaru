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

Starred channels and sections come first. The rest follow a custom order, name, last activity, or creation. The global Chat setting picks the order, and a project's Chat settings can override it. The default channel has no fixed position.

### Private channels and direct messages

Private channels and direct messages exist only in a shared project.

- Any project member creates them. A private channel needs permission to manage channels.
- The creator picks any number of active project members. Each joins at no more than their project access and at most Can comment.
- A start recorded on a phone lists at most 198 people, as many as its one record holds.

A private channel has one or more admins, its founder first:

- An admin makes another person an admin, or takes admin away from anyone but the founder.
- An admin removes people and changes the channel settings from the channel dialog.
- Anyone else can only leave.
- The last admin names another admin before leaving the channel or the project. With nobody else in the channel, they name a project member as admin or delete the channel. Deleting stops sharing the channel and archives it.
- A channel left with no admin says in its dialog that nobody can be added or removed.

### Making a channel private

The project's owner makes an open channel private from its edit dialog, on the desktop that hosts the project. Everyone else sees the switch turned off, with the reason.

- The owner chooses which project members stay. Each joins at no more than Can comment.
- The people who stay keep the channel with all its messages.
- The app removes the channel from the devices of everyone else, once each reaches the channel's desktop or relay. New messages never reach them.
- Their devices still hold the earlier messages in the project's log. The dialog says so before anything changes.
- As in every private channel, nobody can be added while it is private.
- An agent that people could ask in the project must be shared again in the channel.
- `#general` always stays open. Reason: a device without it creates its own empty copy.
- A channel already shared with someone outside the project, or one that holds a row its creator does not sign for, cannot become private.

### Opening a private channel

An admin of a private channel opens it to the whole project from its edit dialog, on a computer. Everyone else sees the switch turned off, with the reason.

- The app asks for confirmation first. It says that everyone in the project will read all messages, including those sent while the channel was private.
- An agent shared with everyone in the channel then also takes requests from the whole project.
- When the computer that keeps the channel is away, the dialog says that the channel opens once that computer syncs.
- An opened channel follows the project's people. Nobody is added to it or removed from it on its own, and it shows no admins.
- Its owner makes it private again on the computer that keeps it, and chooses again who stays. Reason: that computer keeps the channel's people and its key.

### Direct messages

Direct messages have no admins. A direct message is with exactly one other member. Opening it again from either side reaches the same conversation.

### Unfinished setup

A private channel or direct message whose founding did not finish stays on the creating device as held. Nobody else sees it. Its rail row offers to finish the setup or to discard it.

- A person whose admission was refused or not yet possible shows as not added. Finishing the setup retries them.
- The creating desktop also retries on its own.
- The people waiting for admission are device-local and never replicate.

### Starting from a phone

A phone cannot found a private conversation. Founding signs its charter with the person key and anchors the conversation on a desktop ([Collaboration security](../../data/security/collaboration.md)). Instead, the phone records a start in the person's own space, and a desktop of the person that holds the person key founds it.

- The project anchor acts first when it is a live desktop of the person. Otherwise, or when that desktop lacks the key or stays silent, another live desktop with the key acts.
- The project refuses a second founding of one start, so two desktops never create two conversations.
- The always-on server never acts on a start, because it never holds the person key.

The phone lists its starts with their state. A start fails for lack of the key only when no live desktop holds it. A failed or waiting start can be discarded, and a failed one retried. A founding that completes after a Discard keeps its conversation. With no desktop that could act, the phone says that a computer must be added to sync. A failed or discarded start drops after 30 days.

### What project members see

Project members can see that a private channel or direct message exists, its kind, how many there are, and when each was founded. Reason: the project's authorization log binds each one as a child space. They never see its name, its people, its partner, or its contents.

### Current state

- The channel setup dialog has a private option with a member picker.
- The Channels section of the rail lists private channels with a lock after the project's channels. They never appear in personal sections, channel pickers, or `#` references.
- The Direct messages section lists direct messages, titled with the other person's name, and starts a new one.
- When the project is not shared, or this device cannot set a private conversation up, these actions say why.

A direct message opens in the Chat timeline. Its composer takes text, images, pasted text attachments, [scheduled sends](#scheduled-sends), `#` links, and `@` mentions of its two people. It has no agents, reply threads, or channel settings. [Editing and deleting](#editing-and-deleting) and [reactions](#reactions) work as in channels.

- A scheduled direct message stays on its author's devices until it posts.
- Attachment files live in the conversation's own space, so they reach only its two people.
- A direct message whose other person left the project stays readable, but posting, editing, reacting, and scheduling there are refused.
- A direct message that reaches nobody yet, because it is held or its partner is not added, says so and offers Finish.
- A direct message row counts the other person's messages past its read position. Read positions are personal and never leave the person's own devices.

### Attention and unread state

The rail lists no notifications of its own. Work that waits for the person appears in the [notifications list](../notifications.md).

- Channel rows mark a channel whose work waits for an answer, an approval, or a review. Working and queued work show no marker.
- A channel row counts unread top-level messages plus new replies in threads the person started or replied in.
- A failure dot shows while the channel holds a failure the person has not seen. Opening the channel clears both.
- When work in another reply thread starts to wait for the person, a screen reader announces it, with the same holding as notifications. A Chat setting turns this off.

### Header, ordering, and archived channels

The header breadcrumb shows the group, project, and channel. Inside a project it also shows the open view. The header project navigator leads from a group to its projects, from a project to its views, and from a Chat view to its channels. It has no search field.

In the custom order, channels and personal sections move by drag or by menu. Each project keeps its channel order in the vault config. Section order stays device-local with the sections.

A channel picker control can list archived channels after the active ones, marked as archived. Opening an archived channel shows its readable history.

### Channel dialog

One dialog manages a channel. The sidebar opens it as Edit channel, with the name, topic, personal section, people, and agents. The people button in the channel header opens the same dialog with only the people and agents.

Changes to people and agents apply at once. Save covers the name, topic, and section. The dialog also shares the channel, so Chat has no separate Share button. The first invitation or code shows what the channel carries before anything is shared. The gear next to Agents opens the channel's agent settings in the same dialog.

A channel name holds only lowercase letters of any script, marks, numbers, underscores, and dashes. This follows Slack, so agents read and write names without symbols. Other characters become dashes as the user types. A name is unique in its project, ignoring case.

- The local person is always a member. Leaving is an action on the channel itself, and the last person cannot leave.
- An added agent takes the channel's access level, as [Channel-centered agent configuration](channel-configuration.md) describes.
- Removing an agent that has active work asks for confirmation and states the impact.

A channel never shows an in-feed prompt to add agents.

### Shared projects

A channel in a project shared with other people follows that project's access. Posting and channel notes need comment access. Creating, renaming, archiving, or adding agents needs permission to manage channels.

Messages from other people show your contact name for them, or else the name they published in the project. A name written into the message never counts. An author with no known name shows as an unknown member.

Another person or a published agent opens an identity card with their names and contact state. A person's card offers a direct message and block or unblock. An agent's card names its owner.

A shared channel takes people and published agents only. It refuses unpublished local agents, references to an execution environment or a channel outside the shared project, and agent instructions. Agent work and scheduled messages stay on the person's own devices. The channel's agent access syncs, but a level from another person can only narrow this person's own ([Agents and coordination](agents-and-coordination.md)).

A person added to one channel of a shared project, without the project, receives that channel and its timeline. Removing them from the channel purges it from their devices. Planned: the guest's entry for such a channel. Until then, the channel appears in no project list or search.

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

Search covers active or archived conversations. Opening a result restores the conversation and position without loading its complete history.

## Messages and replies

Messages are durable records authored by participants. They can hold text, attachments, references, replies, mentions, and provenance for generated content.

A `#` link names a channel, task, or Notes page of the conversation's project. It shows the current title while its target is readable, and otherwise the posted label, marked unavailable. Choosing it opens the target in its project. Agents read only the label.

Reply threads keep detailed work out of the main channel. A message that mentions a person, an agent, or a channel opens its reply thread when posted. Folder, file, and environment references alone open none. A provider run started from a reply posts concise state and results to the main timeline. Detailed execution stays inspectable in the linked run.

On desktop, an open reply thread can move into a workspace tab of its own. The tab stays on its thread, and closing the thread closes the tab.

### Channel notes

Channel notes are short facts a channel keeps about how its work goes, such as a style rule or a decision. Any person in the channel can add, edit, or delete one. AI agents cannot write notes. An agent can suggest up to three per run, and a person saves, edits, or dismisses each suggestion. When one device deletes a note while another edits it, the deletion wins.

### Devices and conflicts

All of a person's devices can post and edit. A post written offline syncs when its device reconnects. It lands after the messages that device had seen, so it can appear above messages another device already read. Two devices can create channels with the same name at once. Both channels stay, and either can be renamed.

When two devices edit one message, one channel's name or topic, one channel note, or one agent profile at once, one version shows. Settings > Chat lists the conflict so either version can be kept.

### Editing and deleting

In every kind of conversation, a person can edit or delete only their own messages. Agent messages and system rows offer neither action.

- Editing loads the message into the composer. Saving writes a new revision marked edited. The edit starts no agent work, even when the original did.
- Deleting asks for confirmation. Then every device shows a "Message deleted" placeholder. The text, links, and attachments are gone, and a reply thread it opened stays reachable.

### Reactions

In every kind of conversation, a person who can comment reacts to a posted message with an emoji.

- A person adds or removes only their own reactions. Every replica refuses a reaction written in someone else's name.
- Each reaction shows how many people left it and who they are.
- Reactions reach everyone who can read the conversation.
- A deleted message shows no reactions.
- Provider output and scheduled messages take no reactions, since they live on one device until posted.

## Composer

Channels and reply threads share one composer. It supports drafts, attachments, replies, explicit agent mentions, provider interactions, and scheduled sends.

A message can be sent without invoking AI, and plain conversation never silently becomes execution. Typing an agent name without `@` suggests a mention chip. The text stays prose until the chip is chosen, and nothing runs until Send.

A long paste becomes a text attachment, and a paste over the attachment limit is refused. The composer removes pasted invisible direction and zero-width characters with a notice.

The user can also speak a message. See [Dictation](../dictation.md).

### Scheduled sends

A scheduled send posts once at its time, or repeats daily, on weekdays, weekly, on chosen days, or every few hours.

- Scheduled messages sync, and the device each one names posts it. Other devices can cancel it.
- A repeating occurrence that its device missed by more than 10 minutes is skipped, not sent late.
- A repeating occurrence that falls in the sending device's quiet period or Focus phase waits until it ends. It is skipped when the next occurrence comes first.
- A one-time message keeps its chosen time, even in a quiet period.
- Each occurrence posts once, even when two devices try to send it.
- A posted scheduled message acts as a local post: it steers active work, continues reviewed work, and starts new work.
- A message fails without posting when its device can no longer reach the conversation, or its channel, thread, or mentions no longer allow it. It shows the reason until it is cancelled.

The list of scheduled messages shows each one as it will post, with send now, copy, edit, and cancel actions. Editing loads the whole message, time, and repeat rule into the composer. Saving replaces it on every device. Editing is refused while the message is being sent or after it was sent. An edit made on another device during sending is lost.

### Formatting

Formatting follows Slack. A text selection shows a toolbar for bold, italic, strikethrough, lists, quotes, inline code, and code blocks, each with Slack's shortcut. Messages are stored as Markdown, so there is no underline. Touch selections keep the platform selection menu.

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

- A waiting reply can be steered into the current turn, removed, held, resumed, or reordered.
- A held reply keeps its place and is never delivered until it resumes. Delivery takes the first reply that is not held. Hold and order sync to every device.
- Editing a waiting reply replaces the draft until the edit is saved or discarded, without attachments, references, or scheduling.

### Work status in the thread

- While work runs, a card above the thread composer shows the agent's latest plan: the steps done and the step in progress.
- Each working run has its own Stop working control, also reached by the stop shortcut and `/stop`. So a reply can always be sent while work runs.
- A post has no folder control and chooses a model only through `/model`. Work runs in the folder and on the model the channel resolves, as [Channel-centered agent configuration](channel-configuration.md) describes.
- The reply thread names the working folder of its newest run when the project has more than one active working folder, or says the run has no folder.
- An agent's context usage shows in its identity card, and provider limits show in `/status`.

### Slash commands

Slash commands are discoverable actions, not an alternate security model. They can change presentation, select an interaction mode, or start a typed application action. They cannot bypass project, folder, provider, or confirmation boundaries.

- The composer lists workspace commands only from command folders that resolve inside the workspace, so a repository link cannot point elsewhere. User-level command folders may link anywhere.
- In channels and threads, `/` offers the app commands that apply there (schedule, attach images, stop work, status) with the agent provider's commands. `$` offers the provider's skills.
- Both insert text into the message. Provider actions that act on a session directly, such as compacting it, are not offered there.

When a message looks actionable but lacks an authorized target or a clear objective, Chat keeps it as conversation or asks for clarification. It never guesses a working folder or broadens authority.

## Timeline

The timeline combines organizational messages with normalized run events in canonical order. It has stable anchors and enough provenance to show who requested work, which provider executed it, what authority applied, and what it produced.

Channel messages and replies render the same safe Markdown as provider output. Mentions and references stay interactive inside it.

Routine low-level provider events can fold after settlement, but errors, interactive requests, decisions, file changes, checkpoints, and final results stay easy to find. Folding never deletes history. Long tool output loads in full only when opened.

## Attachments

Ganbaru copies images and bounded text context into managed vault storage. The record keeps display metadata and its owning conversation or message. External absolute paths are never portable attachment identity.

Unsupported, oversized, missing, or unsafe files fail explicitly. Previewing an attachment does not grant the provider access. A run receives an attachment only when its typed request and authorization include it.

- A free-form answer to a provider question can carry images and pasted text attachments. It cannot attach in a thread without a working folder on this device.
- A device without local execution, such as a phone, attaches only to the project's primary working folder.
- Agent work accepts a message's attachments from any folder of the project it runs in.

## Responsive behavior

Desktop and mobile use the same conversation model. On narrow screens, channel navigation temporarily replaces the conversation instead of covering it. Android Back unwinds navigation, reply, request, and composer layers before leaving Chat.
