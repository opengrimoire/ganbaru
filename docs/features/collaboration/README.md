# Contacts and invitations

Status: Partial. Implemented: the person identity, the signed contact card, contact requests delivered over the LAN or through the recipient's mailbox, contacts with trust scopes, and blocking. Implemented in source, with physical two-person acceptance pending ([collaboration acceptance](../../testing/collaboration.md)), and with Notes pages, projects, Chat channels, and Chat conversations as the kinds a release shares (Notes folders stay behind the list of shareable kinds): the person mailbox on a self-hosted relay, sharing a scope, inviting a contact or redeeming an invitation code, accepting, declining, and leaving, member access changes and removal, stopping sharing, ownership transfer, and delivery through the sharer's relay when their vault uses one ([Collaboration security](../../data/security/collaboration.md)). Sending and receiving invitations needs a person mailbox on a relay for each person, even on one network, and the [user guide](guide.md) explains sharing for non-technical users. A desktop creates its mailbox from a relay setup code under Settings > Contacts > Invitations. Every invitation shares the full current content; the history boundary that starts at acceptance is planned. On Android only the received invitations, their decline, a scope's access list and share summary, and agent grants work; everything else answers `desktop_only` ([Android capabilities](../../platforms/android/architecture-and-capabilities.md)). Private channels and direct conversations of a shared project are implemented in source ([Conversations](../chat/conversations.md)). Not implemented: groups, direct conversations outside a shared project, contact pictures, consumption of once permissions, Calendar invitations, and a surface whose picker lists contacts. Outside shared Notes pages, projects, and Chat channels and conversations, AI agents are still the only participants in any space. Controls whose behavior is not implemented keep their final appearance and are inert, as described in [Unavailable controls](#unavailable-controls).

This document owns the shared model for human collaboration: identity, contacts, invitations, roles, and the surfaces where people and AI agents appear. Feature documents link here instead of repeating it. Authorization rules are owned by [access control](../../data/access-control.md); delivery, encryption, and conflict handling are owned by [device linking and synchronization](../../data/sync.md).

## Why

Ganbaru already coordinates work between a person and AI agents added to channels, each channel setting one access level for its agents. Human collaboration adds other people to the same model instead of a second one. One picker and one member list serve people and agents alike, so the only visible difference between adding a colleague and adding an AI agent is that the agent takes the channel's access instead of a role. Users who know chat and planning apps should recognize the flow immediately: pick from contacts, choose a role, done.

## Vocabulary

- **Person:** a human participant with a locally generated identity. The local person is the vault owner described in [Profile](../profile.md).
- **Contact card:** the shareable public identity of a person: public key, display name, optional full name, avatar, and an optional self-hosted relay address, as a QR code or a pasteable code.
- **Contact:** a person whose contact card was accepted. Contacts are the only people who can send anything to the local person.
- **Trust scope:** what a contact may do unsolicited: invite the local person to shared spaces, or message them directly. Each permission has a duration.
- **Space:** anything a person can be invited to: a group, a project, a channel, a Calendar event, a Notes page or subtree, or a direct conversation.
- **Invitation:** a request to join one space with one role and one history boundary.
- **Role:** a named preset of capabilities for one space, or a custom set.
- **Participant:** a person or AI agent acting in a space through a membership.
- **Agent:** an AI participant owned by exactly one person. See [Agents and coordination](../chat/agents-and-coordination.md).

## Identity and contact cards

A person is a key pair generated on their own device, in the same way device linking already gives each device an identity. There is no Ganbaru account, no hosted directory, no username search, and no discovery by email or phone number. The contact card is the only entry point, and a person hands it out deliberately.

The card carries the display name and avatar color from Profile, never the full name or anything else in the vault, and is signed by the person key so a tampered card is rejected. A name holding control, bidirectional, or invisible characters is refused, both when a card is decoded and when Profile saves the name; zero-width joiners stay valid for emoji sequences and Persian and Indic scripts. Names from other people are displayed in a bidirectional isolate so they cannot reorder surrounding text. It also carries the person encryption key, an X25519 key derived from the person key so every device holding the key derives the same one and signed inside the card, which messages to the person are sealed to. A delivery hint names the private LAN address and certificate fingerprint of the vault's coordinator, and an optional mailbox names a self-hosted relay as a DNS name or IP literal with a port (loopback, unspecified, multicast, and link-local addresses and `localhost` are refused when a card is decoded, while private LAN addresses stay valid), its certificate pin, and a random mailbox id; the longest card is 471 bytes. Cards are version 2 and version 1 cards are refused. It is shown in Settings as a QR code for phones and a copyable code for desktops, the same two forms device linking uses; the card needs a complete display name before it exists. Regenerating the card invalidates the previous one for new contact requests; existing contacts are unaffected.

The person key is generated on the device that has no coordinator pin, normally the coordinator, and follows the person to linked devices through [device linking](../../data/sync.md#contacts-and-contact-requests). The card is unavailable on a linked device until its key copy arrives.

What a contact sees of a person is limited to the display identity and to content inside spaces they share. Identity visibility follows the same boundaries as content, so a contact never learns which other spaces, contacts, or devices a person has.

## Contacts and trust

A contact request is the only unsolicited message in the system, and it can only reach a person through a card that person handed out. The recipient sees the sender's display identity and a verification code, and accepts, declines, or blocks. The verification code derives from the person key alone, so it stays the same across regenerated cards. It has 16 characters (80 bits), because a code that can be searched offline for a colliding key needs more than the 12-character (60-bit) codes compared live during device linking; each person sees their own code under their card, and both sides see the other's code on pending requests. Acceptance is mutual: both people become contacts of each other. A sent request stays pending for seven days while the sender's device polls the recipient's delivery hint. When no local path answers and the card names a mailbox, a desktop leaves the request there, and the answer returns through the mailbox on the sender's card, so each person needs one for an exchange across networks. Both sides see their pending requests in Settings, and the sender can cancel. The sender chooses the trust scope for the future contact when sending, from the defaults in Settings, and the recipient chooses theirs when accepting.

Each side then decides what the other may do without asking. The trust scope has two independent permissions:

- **Can invite me:** the contact may send invitations to shared spaces.
- **Can message me directly:** the contact may start or continue a direct conversation.

Each permission has a duration: until revoked, for a fixed period, or once. A once permission is consumed by its first use, and an expired permission silently stops delivery until renewed. Durations exist so a person can accept an invitation from someone without granting them a standing line of communication. Timed grants are stored with their expiry and shown as remaining days; editing a contact's trust restarts a timed grant from the moment it is saved.

Blocking a person removes them as a contact, rejects everything they send, and hides them from pickers. A blocked person receives no signal that they were blocked. Unblocking restores nothing automatically; a new contact request is required.

Contacts are the person's own social graph and belong to the portable vault, so they follow the person across their linked devices. Contacts, pending requests, and card regeneration can be changed on any linked device and reach the others automatically; a block made on any device wins over an accept made at the same time on another.

## Invitations

An invitation names one space, one role, and one history boundary: the entire retained history of the space, or only what happens from the moment the invitation is accepted. The boundary applies to channel history, page content and comments, task history, and event details alike, matching the history choice that [Notes access](../notes/links-and-collaboration.md#access) already requires when prior content would become readable.

Invitations can only be addressed to contacts with the invite permission, so the participant picker never offers strangers. Inviting someone who is not yet a contact starts with the contact card exchange, or with a single-use invitation code: the code carries the inviter's card, its redemption returns the redeemer's card for the inviter to approve, and only then can an invitation follow. The desktop that issued a code lists the scope's outstanding codes, without their text, and revokes one until its redemption is approved. An invitation from a contact without the invite permission, or from someone who is not a contact, is held for review instead of prompting; one from a blocked person is dropped.

An invitation is pending until it is accepted, declined, revoked by the sender, or expires. Today the invitation and its acceptance lapse after at most seven days, and a lapsed invitation ends the invitee's join, but the admission it left in the space log stays until a member who manages members removes it. Pending invitations are visible to both sides: the recipient in Settings > Contacts, the sender in the member list of the space with a pending marker. Declining sends nothing today, so the sender sees the invitation lapse; telling them that it was declined, without a reason, is planned.

A received invitation shows whether its sender is a contact, the invitation trust they hold and whether it is still in effect, the sender's verification code to compare out of band, and whether accepting makes content from before the acceptance readable.

A desktop announces each presented invitation with one system notification, once per device, including invitations that arrived while the app was closed; opening it shows the invitation. Invitation notifications are a portable on or off choice, whether a notice names the scope and the inviter is a device choice that starts off, and nothing is announced during a Focus phase on that device until it ends. Held invitations are never announced. Android shows no invitation notifications yet.

Acceptance depends on the space, because consent is given once at the level where it matters:

- **Group and project:** explicit acceptance, with the role and history boundary shown before accepting.
- **Channel:** adding a project member to a channel needs no acceptance; joining the project was the consent. A person outside the project joins one channel as a guest through an invitation to that channel: they hold the channel and its timeline alone, never the project row or its other channels, and removing them from the channel purges it from their devices.
- **Calendar event (planned):** an attendee response, accepted, tentative, or declined, using the same response model as imported attendees.
- **Notes page or subtree:** explicit acceptance, like a project invitation scoped to a page.
- **Direct conversation:** no invitation. A conversation exists as soon as a contact with the direct-message permission sends the first message. A direct conversation can include several contacts, each of whom granted that permission to the person who started it.

## Roles and capabilities

A role is a preset over one capability set. The capabilities are grouped so a person can understand a role at a glance and open the full matrix only when they choose Custom:

| Group | Capabilities |
| --- | --- |
| Conversation | Read history, participate, assign work to agents |
| Content | Create and edit Notes, create and edit tasks, edit Calendar events, share pages |
| Management | Manage channels, manage members, manage agents, edit space settings |
| Execution (agents only) | The channel's access level, as defined by [channel configuration](../chat/channel-configuration.md) |

One access ladder applies everywhere:

- **Can view:** reads only.
- **Can comment:** reads, comments, and suggests.
- **Can edit:** comments and edits tasks and Notes.
- **Full access:** every capability, management included.
- **Owner:** every capability, held by the founder of the space, who cannot be removed and can transfer ownership explicitly.

In a shared project, the controls follow the viewer's level once it is known: Can view and Can comment get read-only fields, Can edit changes tasks but not the project, its sections, statuses, priorities, fields, and views, and a line says which. In a shared Chat channel, or a channel of a shared project, Can view gets a read-only composer with a line saying why, while Can comment and above post. Personal choices (view settings, starring, groups, timer music) stay editable at every level, and a refused write shows a localized reason.

Restoring page history as an editor keeps other people's comment threads and comments, because only Full access may remove rows that other people's replies hang from.

A guest is not a level: it is a person whose access covers only the pages or channels they were added to, because each shared item is its own space. A channel guest holds the channel and its timeline and nothing else of the project, not even the project row; only the project's owner, on the anchoring device, can share a channel further (Partial: Chat sharing and guest channels are implemented in source, while the guest's entry for a channel outside any project list is planned). Every device enforces the level, so a modified client cannot exceed it; [Access control](../../data/access-control.md#people-in-spaces) owns the rule.

Every member row shows the role name and a one-line summary of what differs from the default, for example the history boundary or a custom restriction. Choosing Custom shows the matrix with the preset's values filled in, so a custom role is always an edit of a preset rather than a blank form.

Access inherits downward, and the broadest grant wins:

- A person keeps at least their group access in every project of the group that inherits from it, and a project can raise it. A project that should be narrower does not inherit, and lists its own people. A project inherits only while its group keeps the same owner and stays open.
- A project's access is the default for its channels. A channel membership can further restrict history or participation.
- An agent acts within the intersection of its owner's access and the channel's access level, and never holds management capabilities.

For agents, no layer widens another, as in access control: an agent keeps the channel's access level. The access levels for people reuse the same vocabulary so one member list can present both.

## Agents and people as one model

A person has an identity and access. An agent has an identity and a provider with its default model, and the channel sets its access, instructions, and model override. Everything else is shared:

- The same picker lists contacts and the agents of detected providers, and offers to invite a person at the end of the list. A picker lists only the kinds its target can take: today Chat channels list agents, because people join a channel through Share, and Calendar offers no picker until contacts can be invited to an event. Agents and contacts are confirmed as separate kinds, so a contact is never added as an agent.
- The access step for a person presents a role preset, a summary line, a history boundary, and a Custom expansion; an added agent needs no step, because it takes the channel's access.
- The same member rows, grouped as People and Agents, with the local person pinned first.

An agent executes only on devices of the person who owns it. Other members of a space can mention it and assign it work only when the owner enabled assignment from others; a mention from someone else never widens what the agent may do.

## Where people appear

- **Chat channels:** the channel dialog edits name, topic, section, and members together, and the header opens a details panel with the topic and members. Both use the shared picker and access step, and the header carries the Share entry. A member is notified only of a message that mentions them or is written to them in a direct conversation, and what each member has read stays on their own devices. See [Conversations](../chat/conversations.md).
- **Chat sidebar:** no direct messages or contacts entry; direct messages are planned as a separate tab, and contacts and invitations stay in Settings > Contacts.
- **Settings > Contacts:** the person's contact card (until pressed, the QR and code show a blurred placeholder that is not derived from the real identity, so a shared screen leaks nothing), contacts with their trust scopes and expiry, the invitations inbox, and blocked contacts. On a computer, the Invitations tab opens with the mailbox setup: without a mailbox it takes a relay setup code, and with one it names the relay. The Share dialog sends an invite refused for a missing mailbox there. Received holds invitations with their join progress, ownership offers to answer, a redeem action for invitation codes (an expired code, one this computer already used, and one's own code each say so), and the codes this computer redeemed that still wait for approval, kept across restarts until they lapse or are removed; a code its inviter revoked says so instead of waiting. Clearing the earlier invitations hides them on this device only; their records stay until they expire, so a copy that arrives again is still refused. Sent holds the people who used a code and wait for approval (with the verification code to compare), approved invitations that have not arrived yet (sent once the person is reachable, with the text to copy), and the ownership offers made, each named by its item and withdrawable until it is accepted. An invitation from someone who is not a contact shows their verification code to check. A waiting count badges the Contacts entry, and a desktop notification announces a new invitation and a finished join. The Share dialog says up front why an item can't be shared from this device (a kind that isn't shareable yet, a phone, a parent shared with everyone inside it, a parent someone else owns, or a parent shared from another computer), and surfaces hide their Share entry in those cases. It creates a code for the scope, lists the outstanding codes this computer made for it with Revoke, and says in one sentence how changes travel: through the server once a pass of this app run used it, over a direct connection (with the owner's way to set up a server on a computer when the vault has none), or with a problem that a server reported, with a retry in place that stays pending until a pass reports. Paused sync says so with a way to resume it, and a state that no pass observed yet, or that could not be read, says that it isn't known. A people change of this device that waited too long to be accepted shows in the dialog until it is made again, takes effect, or is 16 days old (twice the age at which a waiting change lapses). A phone lists invitations, declines them, shows who has access, and changes agent grants; accepting, approvals, codes, ownership answers, and sharing changes happen on a computer. AI agents stay under Settings > Agents while they are only usable in Chat.
- **Projects:** a Members section in project settings with the Share entry that opens the [Share dialog](#share-dialog) and, for a shared project, its people grouped by whether they have access, have not joined yet, or lost access, then its guests, who reach only items inside it that were shared on their own before the project, each with those items (guests of an item shared after the project are not listed yet); and the task assignee picker, limited to the project's active members. The reviewer picker is planned. Groups have the same Members list. See [Projects](../projects/README.md).
- **Calendar (planned):** attendees chosen with the shared picker, each with a response chip, next to imported attendees that stay read-only. See [Event editing](../calendar/event-editing.md#meeting-metadata).
- **Notes:** a Share entry on a page header, in the menu of each page and folder row, and on a database view for its containing page, since a database is shared with the page that holds it. See [Links and collaboration](../notes/links-and-collaboration.md#access).

## Share dialog

One Share dialog serves every shareable item, opened from the item's Share entry: the project settings, the Notes page header and page and folder row menus, and the Chat channel header. Sharing an item for the first time first shows what it carries: its pages, databases, attachment size, and the links that point outside it, which its members see as "No access". Beside the entry, an avatar stack shows the first people with access. It lists the people with access and their levels, invites a contact at a level, offers a code for someone who is not a contact yet, and links to adding a contact when the search finds nobody. A level granted on a parent shows as inherited, and the broadest grant wins as described above. On a phone the dialog is a bottom sheet that shows who has access and says in one sentence to continue on a computer for changes. Once a project, channel, or conversation is shared, the dialog also lists the person's agents and who may ask each for work, as described in [Agents and coordination](../chat/agents-and-coordination.md). Agent grants are the one sharing change a phone can make, from the same list.

Rows of shared items carry a small badge: "Shared with N people" for items the person shares, "Shared with you" for items someone else shares, and "Finishing sharing" while the first share has not reached the other devices yet. The Projects and Chat sidebars and the Notes project home carry a "Shared with me" section listing the items others share with the person, each with the place it lives in when its managers show it, then invitations still joining and shares whose access ended. Each sidebar lists only the kinds it can open, and a joined item it holds right now opens; joining rows, ended rows, and items no sidebar can open yet, show as plain text with a short reason. A shared Notes page whose project this device lacks opens through a shell that holds only the shared root, so its breadcrumb stops at that root; since a Notes home is always scoped to a project, such pages list only in the home of the first project in sidebar order, or in the unscoped home when the vault has no projects. A failed read of the list shows its error with a retry in the section. A failed read of who has access shows its error with a retry at the Share entry: inline in project settings, and behind an alert button in headers. One frontend capability check over the same list answers what the person may do on an item, given its chain of parents; it answers unknown until a read lands or after a later read fails, so a control guarding a write fails closed, and the backend stays the authority. A Notes page in a shared space opens read-only for a person without edit access, with every write control hidden or inert and comments still reachable from a block menu or a text selection when they may comment, and stays read-only while that check has not answered or after it failed, which shows its error with a retry under the title. A reader can still open and close toggles, a change that stays on that view, and can open database rows, while database row, value, and relation edits stay locked.

## Sharing a whole project

Sharing a project shares its tasks, Notes pages and databases, and channels at once, and its first-share summary counts them. The working folder's files, private channels, Calendar events, and Focus history stay with each person and the summary says so. The project's Focus playlist, work environment, and blocker choices stay personal and empty in a shared project, and its tasks hold no reminders; the summary names only the reminders, the one cleared value people see on the tasks, and a shared project's task detail says why it offers none. Task activity naming a Calendar event (the scheduled and unlinked rows) never leaves the device that wrote it, for any project and whenever it is written, so no space carries a personal event id; the cost is that a person's own devices do not exchange those rows either. The share also forgets the ones recorded while the project was personal, so its history reads the same on every device. Task dates stay, since they are the task's own planning fields.

Items shared on their own before the project (a folder, a page, or a channel inside it) are listed in the summary. By default each one joins the project: the project's people reach it, and the people it already had keep their own grants, so a guest of one page still reaches only that page, and a person with their own grant in a joined share keeps it when they leave or are removed from the project. A share the sharer keeps separate stays restricted to its own people, so the project's people never see it. A share stays as it was when another person owns it, another computer anchors it, or items inside it are shared on their own, and the summary says which. A share joins only once its anchor accepts the request, so the share command reports a request still waiting as asked, and the shared project's dialog lists each earlier share as part of the project or not, which makes a refused or stalled join visible. The first-share summary has a switch on each share that would join, so the sharer can keep it separate, and the shared project's dialog offers to ask again for a share that did not join. The space logs cannot tell a join still waiting for its anchor from one that did not happen, so the dialog remembers what each share and ask-again command answered while the app runs: a request still waiting shows as waiting with nothing to press, since asking again would send a second request, and one asked again that still did not join says so and can be asked once more. After a restart, a waiting join shows as not part of the project until its anchor accepts it. A project an earlier share joined keeps its owner, because a joined share follows its project only while both have the same owner. The project's people's devices enroll in a joined share through the project, as they do in an item shared inside it, so its rows reach them; a device that reaches the project's sharing computer only through the relay does not learn of a joined share yet.

Stopping a project share is refused while a share that joined it stays shared, as it is while an item shared inside it stays shared, so the joined shares stop first, since a join cannot be undone, and stopping a joined share also ends the access of the people it had on its own; the confirmation says that items kept apart from the project stay shared with their own people.

## Safety and privacy

- Nothing is discoverable. Without a handed-out card there is no way to reach a person.
- Removal and revocation stop future reads, context assembly, notifications, and exports immediately, and never rewrite legitimate shared history. They cannot erase copies another person already holds, and the app says so where it matters.
- Each space has an anchor that orders membership and role changes; editing never waits for it, and an organization can run it always-on on hardware it controls. Offline edits by a removed member that the anchor had not received become late changes that an admin restores or discards. See [Device linking and synchronization](../../data/sync.md#topology-and-authority).
- Mentions, links, and references identify context and never transfer access, for people exactly as for agents.
- Each person's own planning around a shared project stays theirs: the Calendar events they link to shared tasks, Focus runs on those events, and where their device keeps the project's managed folder. Scheduling a shared task leaves its dates and activity unchanged for everyone, and a joined project's folder takes a safe local name whatever name its creator chose.
- Anti-burnout defaults apply to people as to agents: no read receipts, typing indicators, or online presence are required for the model, and none are planned as defaults.

## Unavailable controls

Collaboration controls ship before their logic so the complete experience can be judged. A control whose behavior is not implemented keeps its final appearance and placement, shows the not-allowed cursor, is marked unavailable for assistive technology, and does nothing when activated. There is no muted color, badge, tooltip, or explanatory copy; the product does not narrate its own roadmap in the interface. The shared `control-unavailable` utility in [UI foundations](../../architecture/ui-foundations.md) is the only way to mark such a control, so removing it later is a search, not a redesign.

## Open decisions

- Whether AI agents move from Settings > Agents to Settings > Contacts once an agent can act outside Chat.
- Whether a space owner can delegate ownership transfer to administrators.
- Group direct conversations beyond a small fixed size.
