# Contacts and invitations

Status: Partial. Contacts are implemented. Sharing with contacts is implemented in source, with physical two-person acceptance pending ([collaboration acceptance](../../testing/collaboration.md)).

This document owns the shared model for human collaboration: identity, contacts, invitations, roles, and the places where people and AI agents appear. Feature documents link here instead of repeating it. [Access control](../../data/access-control.md) owns authorization rules. [Sync](../../data/sync.md) owns delivery, encryption, and conflict handling. The [user guide](guide.md) explains sharing for non-technical users.

The current state is:

- **Implemented:** the person identity, the signed contact card, contact requests delivered over the LAN or through the recipient's mailbox, contacts with trust scopes, and blocking.
- **Implemented in source:** the person mailbox on a self-hosted relay, sharing a scope, inviting a contact or redeeming an invitation code, accepting, declining, and leaving, member access changes and removal, stopping sharing, ownership transfer, and delivery through the sharer's relay when their vault uses one. Private channels and direct conversations of a shared project are also implemented in source ([Conversations](../chat/conversations.md)). [Collaboration security](../../data/security/collaboration.md) owns what sharing protects.
- **Shareable kinds:** a release shares Notes pages, projects, Chat channels, and Chat conversations. Notes folders stay behind the list of shareable kinds.
- **Planned:** the history boundary that starts at acceptance. Every invitation shares the full current content today.
- **Not implemented:** groups, direct conversations outside a shared project, contact pictures, consumption of once permissions, Calendar invitations, and a surface whose picker lists contacts.
- **Android:** only received invitations, their decline, a scope's access list and share summary, and agent grants work. Private channels and direct conversations start through one of the person's computers in sync. Everything else answers `desktop_only` ([Android capabilities](../../platforms/android/architecture-and-capabilities.md)).

Outside shared Notes pages, projects, and Chat channels and conversations, AI agents are still the only participants in any space. Controls whose behavior is not implemented keep their final appearance and are inert, as described in [Unavailable controls](#unavailable-controls).

## Why

Ganbaru already coordinates work between a person and AI agents added to channels, and each channel sets one access level for its agents. Human collaboration adds other people to the same model instead of a second one. One picker and one member list serve people and agents alike. The only visible difference is that an agent takes the channel's access instead of a role. The flow matches familiar chat and planning apps: pick from contacts, choose a role, done.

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

A person is a key pair generated on their own device, in the same way device pairing gives each device an identity. There is no Ganbaru account, no hosted directory, no username search, and no discovery by email or phone number. The contact card is the only entry point, and a person hands it out deliberately.

The contact card:

- Carries the display name, the optional full name, and the avatar color from Profile, and nothing else from the vault.
- Is signed by the person key, so the app rejects a tampered card.
- Carries the person encryption key, signed inside the card. Messages to the person are sealed to this key. It is an X25519 key derived from the person key, so every device that holds the person key derives the same one.
- Carries a delivery hint: the private LAN address and certificate fingerprint of the vault's coordinator.
- Can name a mailbox: a self-hosted relay as a DNS name or IP literal with a port, its certificate pin, and a random mailbox id. Decoding refuses loopback, unspecified, multicast, and link-local addresses and `localhost`. Private LAN addresses stay valid.
- Is at most 672 bytes. Cards are version 1, and the app refuses a card of any other version.
- Exists only once the person has a complete display name.

Card decoding and Profile both refuse a name that holds control, bidirectional, or invisible characters. Zero-width joiners stay valid for emoji sequences and Persian and Indic scripts. The app shows names from other people in a bidirectional isolate, so they cannot reorder the text around them.

Settings shows the card as a QR code for phones and a copyable code for desktops, the same two forms that adding a device uses. Regenerating the card invalidates the previous one for new contact requests. Existing contacts are unaffected.

The device without a coordinator pin generates the person key, normally the coordinator. The key follows the person to their other devices through [sync](../../data/sync/people-and-spaces.md#contacts-and-contact-requests). The card is unavailable on another device until its key copy arrives.

A contact sees only the person's display identity and the content inside spaces they share. Contacts, contact requests, the add-contact preview, and the people pickers lead with the display name. A second line shows the full name from the person's card when it differs, and search matches either name. Identity visibility follows the same boundaries as content, so a contact never learns which other spaces, contacts, or devices a person has.

## Contacts and trust

A contact request is the only unsolicited message in the system. It reaches a person only through a card that person handed out, or one they publish to the members of a space they share. Each member publishes their current signed card in the shared spaces they belong to. So anyone who shares a space with a person can send them a request, under the same request limits and blocks.

The Chat identity card of a person in a shared project offers one action:

- Add contact, when there is no request.
- Cancel, on a pending request the viewer sent.
- Accept and Decline, when that person sent a request first.
- Nothing, once they are a contact or blocked.

A contact request works as follows:

- The recipient sees the sender's display identity and a verification code, and accepts, declines, or blocks.
- The verification code derives from the person key alone, so it stays the same across regenerated cards.
- The code has 16 characters (80 bits). An attacker can search offline for a colliding key, so it needs more than the 12-character (60-bit) codes that device pairing compares live.
- Each person sees their own code under their card. Both sides see the other's code on pending requests.
- Acceptance is mutual: both people become contacts of each other.
- A sent request stays pending for seven days while the sender's device polls the recipient's delivery hint.
- When no local path answers and the card names a mailbox, a desktop leaves the request there. The answer returns through the mailbox on the sender's card, so each person needs a mailbox for an exchange across networks.
- Both sides see their pending requests in Settings, and the sender can cancel.
- The sender chooses the trust scope for the future contact when sending, starting from the defaults in Settings. The recipient chooses theirs when accepting.

Each side then decides what the other may do without asking. The trust scope has two independent permissions:

- **Can invite me:** the contact may send invitations to shared spaces.
- **Can message me directly:** the contact may start or continue a direct conversation.

Each permission has a duration: until revoked, for a fixed period, or once. The first use consumes a once permission. An expired permission silently stops delivery until the person renews it. Durations let a person accept an invitation from someone without granting them a standing line of communication. The app stores timed grants with their expiry and shows them as remaining days. Editing a contact's trust restarts a timed grant from the moment of saving.

A person can block anyone known from a contact request or a shared space, from Settings > Contacts or from the Chat identity card, whether or not that person is a contact. Blocking:

- Removes them as a contact and rejects everything they send.
- Hides them from pickers.
- Hides what they post in a direct message after the block, while its history stays readable.
- Silences notifications they cause. Their messages in shared channels stay readable.
- Gives them no signal that they were blocked.

Unblocking restores nothing. Someone who was never a contact still is not one, and a former contact needs a new contact request.

Contacts are the person's own social graph and belong to the portable vault, so they follow the person across their devices. Any device can change contacts, pending requests, and the card, and the change reaches the other devices. A block on one device wins over an accept made at the same time on another.

## Invitations

An invitation names one space, one role, and one history boundary. The boundary is either the entire retained history of the space or only what happens after acceptance. It applies alike to channel history, page content and comments, task history, and event details. It matches the history choice that [Notes access](../notes/links-and-collaboration.md#access) requires when prior content would become readable.

Sending and receiving invitations needs a person mailbox on a relay for each person, even on one network.

An invitation goes only to a contact with the invite permission, so the participant picker never offers strangers. To invite someone who is not a contact yet, start with a contact card exchange or a single-use invitation code. Invitation codes work as follows:

- The code carries the inviter's card. Its redemption returns the redeemer's card, and the inviter approves it. Only then can an invitation follow.
- A code offers any level up to Full access and never ownership. Ownership goes only to someone already a member, so the owner knows who receives it.
- The desktop that issued a code lists the scope's outstanding codes with their level and text.
- That desktop can change the level of an unused code in place. The level stays on that desktop until approval, so the code text does not change.
- That desktop can revoke a code until its redemption is approved.
- Every code is signed for a week. The issuing desktop keeps the chosen expiry inside that week, so a new expiry keeps the same code.
- A Full access code expires after one day by default, and any other code after one week, the longest a code lives. The default follows the level until the person picks an expiry.

The app holds an invitation for review instead of prompting when its sender is not a contact or lacks the invite permission. It drops an invitation from a blocked person.

An invitation is pending until the recipient accepts or declines it, the sender revokes it, or it expires. Today the invitation and its acceptance lapse after at most seven days, and a lapsed invitation ends the invitee's join. The admission it left in the space log stays until a member who manages members removes it. Both sides see pending invitations: the recipient in Settings > Contacts, the sender in the member list of the space with a pending marker. Declining sends nothing today, so the sender sees the invitation lapse. Telling the sender that it was declined, without a reason, is planned.

A received invitation shows:

- Whether its sender is a contact.
- The invitation trust they hold and whether it is still in effect.
- The sender's verification code, to compare out of band.
- Whether accepting makes content from before the acceptance readable.

Accepting on one computer brings the item to every device the person syncs, including phones, an always-on server, and devices added later. The private channels and direct messages under the item that list the person come with it.

A desktop announces each presented invitation with one system notification, once per device. This includes invitations that arrived while the app was closed, and opening the notification shows the invitation. A desktop notification also announces a finished join. The rules are:

- Invitation notifications are a portable on or off choice.
- Whether a notice names the scope and the inviter is a device choice that starts off.
- A device announces nothing during a Focus phase until the phase ends.
- Held invitations are never announced.
- Android shows no invitation notifications yet.

Acceptance depends on the space, because consent is given once at the level where it matters:

- **Group and project:** explicit acceptance, with the role and history boundary shown before accepting.
- **Channel:** adding a project member to a channel needs no acceptance, because joining the project was the consent. A person outside the project joins one channel as a guest through an invitation to that channel. They hold the channel and its timeline alone, never the project row or its other channels. Removing them from the channel purges it from their devices.
- **Calendar event (planned):** an attendee response, accepted, tentative, or declined, using the same response model as imported attendees.
- **Notes page or subtree:** explicit acceptance, like a project invitation scoped to a page.
- **Direct conversation:** no invitation. A conversation exists as soon as a contact with the direct-message permission sends the first message. A direct conversation can include several contacts, and each of them granted that permission to the person who started it.

## Roles and capabilities

A role is a preset over one capability set. The capabilities are grouped so a person can understand a role at a glance, and open the full matrix only when they choose Custom:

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

The controls follow the viewer's level once it is known:

- **Shared project:** Can view and Can comment get read-only fields. Can edit changes tasks but not the project, its sections, statuses, priorities, fields, and views, and a line says which.
- **Shared Chat channel, or a channel of a shared project:** Can view gets a read-only composer with a line that says why. Can comment and above post.
- **Every level:** personal choices stay editable, such as view settings, starring, groups, and timer music.
- **Refused write:** the app shows a localized reason.

Restoring page history as an editor keeps other people's comment threads and comments, because only Full access may remove rows that other people's replies hang from.

A guest is not a level. A guest is a person whose access covers only the pages or channels they were added to, because each shared item is its own space. A channel guest holds the channel and its timeline and nothing else of the project, not even the project row. Only the project's owner, on the anchoring device, can share a channel further. This is Partial: Chat sharing and guest channels are implemented in source, and the guest's entry for a channel outside any project list is planned. Every device enforces the level, so a modified client cannot exceed it. [Access control](../../data/access-control.md#people-in-spaces) owns the rule.

Every member row shows the role name and a one-line summary of what differs from the default, such as the history boundary or a custom restriction. Choosing Custom shows the matrix with the preset's values filled in, so a custom role is always an edit of a preset.

Access inherits downward, and the broadest grant wins:

- A person keeps at least their group access in every project of the group that inherits from it, and a project can raise it. A project that should be narrower does not inherit, and lists its own people. A project inherits only while its group keeps the same owner and stays open.
- A project's access is the default for its channels. A channel membership can further restrict history or participation.
- An agent acts within the intersection of its owner's access and the channel's access level, and never holds management capabilities.

For agents, no layer widens another, as in access control: an agent keeps the channel's access level. Access levels for people use the same vocabulary, so one member list can show both.

## Agents and people as one model

A person has an identity and access. An agent has an identity and a provider with its default model, and the channel sets its access, instructions, and model override. Everything else is shared:

- The same picker lists contacts and the agents of detected providers, and offers to invite a person at the end of the list. A picker lists only the kinds its target can take. Today Chat channels list agents, because people join a channel through Share. Calendar offers no picker until contacts can be invited to an event. The picker confirms agents and contacts as separate kinds, so a contact is never added as an agent.
- The access step for a person shows a role preset, a summary line, a history boundary, and a Custom expansion. An added agent needs no step, because it takes the channel's access.
- The same member rows, grouped as People and Agents, with the local person pinned first.

An agent executes only on devices of the person who owns it. Other members of a space can mention it and assign it work only when the owner enabled assignment from others. A mention from someone else never widens what the agent may do.

## Where people appear

- **Chat channels:** the channel dialog edits name, topic, section, and members together. The header opens a details panel with the topic and members, and carries the Share entry. Both use the shared picker and access step. A member gets a notification only for a message that mentions them or is written to them in a direct conversation. What each member has read stays on their own devices. See [Conversations](../chat/conversations.md).
- **Chat sidebar:** no direct messages or contacts entry. Direct messages are planned as a separate tab, and contacts and invitations stay in Settings > Contacts.
- **Settings > Profile:** below the name and picture, the person's contact code and the trust defaults that new contacts start with. Until the person presses it, the QR and code show a blurred placeholder that does not derive from the real identity, so a shared screen leaks nothing. Invitation notification settings live in Settings > Notifications.
- **Settings > Contacts:** contacts with their trust scopes and expiry, the invitations inbox, and blocked people. A waiting count badges the Contacts entry. AI agents stay under Settings > Agents while they are only usable in Chat. The parts are described below.
- **Projects:** a Members section in project settings, described below. The task assignee and reviewer pickers offer only the project's active members. Groups have the same Members list. See [Projects](../projects/README.md).
- **Calendar (planned):** attendees chosen with the shared picker, each with a response chip, next to imported attendees that stay read-only. See [Event editing](../calendar/event-editing.md#meeting-metadata).
- **Notes:** a Share entry on a page header, in the menu of each page and folder row, and on a database view for its containing page, because a database is shared with the page that holds it. See [Links and collaboration](../notes/links-and-collaboration.md#access).

On a computer, the Invitations tab of Settings > Contacts opens with the mailbox setup:

- Without a mailbox, it offers Use this vault's server when the vault uses a relay that can hold it and the desktop holds a vault admin key. For any other relay, it takes a relay setup code.
- With a mailbox, it names the relay.
- Both states say that the server's owner can see the network address.
- The Share dialog sends the person here when it refuses an invite for a missing mailbox.

The Received part of the Invitations tab holds:

- Invitations with their join progress, and ownership offers to answer.
- A redeem action for invitation codes. An expired code, a code this computer already used, and one's own code each say so.
- The codes this computer redeemed that still wait for approval, kept across restarts until they lapse or the person removes them. A code that its inviter revoked, or that expired before the inviter received the redemption, says so instead of waiting.

Clearing the earlier invitations hides them on this device only. Their records stay until they expire, so the app still refuses a copy that arrives again.

The Sent part holds:

- The people who used a code and wait for approval, with the verification code to compare.
- Approved invitations that have not arrived yet, with the text to copy. The app sends each once the person is reachable.
- The ownership offers made, each named by its item and withdrawable until accepted.

The Members section of project settings holds the [Share dialog](#share-dialog)'s people controls in place. The project header's Share button opens it at the members. It works as follows:

- Add people invites contacts at the default level, capped by what the inviter may grant.
- Each person's row changes their level, and removes, withdraws, or leaves. Its menu offers ownership transfer and an end date, which the person can set or remove.
- Generate invite code makes a code without copying it. Each outstanding code shows its level and can be copied, revoked, or given a new expiry within a week.
- Stop sharing sits with the project actions.
- A shared project lists the people with access, then those who have not joined yet, then those who lost access, then its guests.
- A guest of a project reaches only items inside it that were shared on their own before the project, and the list shows each guest with those items. Guests of an item shared after the project are not listed yet.

## Share dialog

One Share dialog serves every shareable item except projects, which share from their settings. The item's Share entry opens it: the Notes page header, the page and folder row menus, and the Chat channel header. Beside the entry, an avatar stack shows the first people with access.

The dialog:

- Shows, on the first share of an item, what the item carries: its pages, databases, attachment size, and the links that point outside it. Members see those links as "No access".
- Lists the people with access and their levels.
- Invites a contact at a level, offers a code for someone who is not a contact yet, and links to adding a contact when the search finds nobody.
- Shows a level granted on a parent as inherited. The broadest grant wins, as described above.
- Lists, once a channel or conversation is shared, the person's agents and who may ask each for work, as described in [Agents and coordination](../chat/agents-and-coordination.md). A project lists them in its settings' Agents section instead.
- Is a bottom sheet on a phone. It shows who has access and says in one sentence to continue on a computer for changes. Agent grants are the one sharing change a phone can make, from the same list.

The dialog says up front why an item cannot be shared from this device, and surfaces hide their Share entry in those cases:

- A kind that is not shareable yet.
- A phone.
- A parent shared with everyone inside it.
- A parent someone else owns.
- A parent shared from another computer.

The dialog creates a code for the scope, and lists the outstanding codes this computer made for it with Revoke. It shows a warning only when delivery needs the viewer:

- An owner on a computer whose vault has no server gets a way to set one up.
- A problem that a server reported comes with a retry in place. The warning stays pending until a pass reports.
- Paused sync comes with a way to resume it.

Delivery that works, or that nothing observed yet, shows nothing. A people change of this device that waited too long to be accepted shows in the dialog until the person makes it again, it takes effect, or it is 16 days old. That is twice the age at which a waiting change lapses.

Rows of shared items carry a small badge: "Shared with N people" for items the person shares, "Shared with you" for items someone else shares, and "Finishing sharing" while the first share has not reached the other devices yet.

The Projects and Chat sidebars and the Notes project home carry a "Shared with me" section. It lists:

- The items others share with the person, each with the place it lives in when its managers show it.
- Invitations still joining.
- Shares whose access ended.

Each sidebar lists only the kinds it can open, and a joined item that the device holds now opens. Joining rows, ended rows, and items that no sidebar can open yet show as plain text with a short reason. A failed read of the list shows its error with a retry in the section.

A shared Notes page whose project this device lacks opens through a shell that holds only the shared root, so its breadcrumb stops at that root. A Notes home is always scoped to a project. So such pages list only in the home of the first project in sidebar order, or in the unscoped home when the vault has no projects.

A failed read of who has access shows its error with a retry at the Share entry: inline in project settings, and behind an alert button in headers.

One frontend capability check, over the same list, answers what the person may do on an item, given its chain of parents. It answers unknown until a read lands or after a later read fails, so a control that guards a write fails closed. The backend stays the authority.

A Notes page in a shared space opens read-only for a person without edit access:

- Every write control is hidden or inert.
- Comments stay reachable from a block menu or a text selection when the person may comment.
- The page stays read-only while the capability check has not answered or after it failed. A failure shows its error with a retry under the title.
- A reader can still open and close toggles, a change that stays on that view, and can open database rows. Database row, value, and relation edits stay locked.

## Sharing a whole project

Sharing a project shares its tasks, Notes pages and databases, and channels at once, and its first-share summary counts them. What stays with each person, and the summary says so:

- The working folder's files, private channels, Calendar events, and Focus history.
- The project's Focus playlist, work environment, and blocker choices, which stay personal and empty in a shared project.
- Task reminders: tasks in a shared project hold none. The summary names only the reminders, the one cleared value people see on the tasks, and a shared project's task detail says why it offers none.

Task dates stay, because they are the task's own planning fields. Task activity that names a Calendar event (the scheduled and unlinked rows) never leaves the device that wrote it, for any project and at any time. So no space carries a personal event id. The cost is that a person's own devices do not exchange those rows either. The share also forgets the rows recorded while the project was personal, so its history reads the same on every device.

The share publishes the person's Chat agents on the project's roster into the space with no grants, within the cap per person, so its tasks and person fields keep naming them. It takes any other local agent off the tasks and person fields, because no other member can use it. It records each removal in task history and says how many it took off. Agents already published into a space stay.

Items shared on their own before the project, such as a folder, a page, or a channel inside it, are listed in the summary. By default each one joins the project:

- The project's people reach it.
- The people it already had keep their own grants, so a guest of one page still reaches only that page.
- A person with their own grant in a joined share keeps it when they leave or are removed from the project.

A share that the sharer keeps separate stays restricted to its own people, so the project's people never see it. A share stays as it was when another person owns it, another computer anchors it, or items inside it are shared on their own, and the summary says which. The first-share summary has a switch on each share that would join, so the sharer can keep it separate.

A share joins only once its anchor accepts the request, so the share command reports a waiting request as asked. The shared project's dialog lists each earlier share as part of the project or not, which makes a refused or stalled join visible. It offers to ask again for a share that did not join. The space logs cannot tell a waiting join from a failed one, so the dialog remembers each command's answer while the app runs:

- A request still waiting shows as waiting with nothing to press, because asking again would send a second request.
- A share asked again that still did not join says so, and the person can ask once more.
- After a restart, a waiting join shows as not part of the project until its anchor accepts it.

A project that an earlier share joined keeps its owner, because a joined share follows its project only while both have the same owner. The devices of the project's people enroll in a joined share through the project, as they do for an item shared inside it, so its rows reach them. A device that reaches the project's sharing computer only through the relay does not learn of a joined share yet.

The app refuses to stop a project share while a share that joined it stays shared, as it does while an item shared inside it stays shared. The joined shares stop first, because a join cannot be undone. Stopping a joined share also ends the access of the people it had on its own. The confirmation says that items kept apart from the project stay shared with their own people.

## Safety and privacy

- Nothing is discoverable. Without a handed-out card there is no way to reach a person.
- Removal and revocation stop future reads, context assembly, notifications, and exports immediately, and never rewrite legitimate shared history. They cannot erase copies another person already holds, and the app says so where it matters.
- Removing a person from a project warns when they started private channels there: a channel where they are the only admin keeps its current people, because the remover sees only who founded each one.
- Each space has an anchor that orders membership and role changes. Editing never waits for it, and an organization can run it always-on on hardware it controls. The anchor turns offline edits that it had not received from a removed member into late changes, which an admin restores or discards. See [Sync](../../data/sync.md#topology-and-authority).
- Mentions, links, and references identify context and never transfer access, for people exactly as for agents.
- Each person's own planning around a shared project stays theirs: the Calendar events they link to shared tasks, Focus runs on those events, and where their device keeps the project's managed folder. Scheduling a shared task leaves its dates and activity unchanged for everyone. A joined project's folder takes a safe local name, whatever name its creator chose.
- Anti-burnout defaults apply to people as to agents. The model requires no read receipts, typing indicators, or online presence, and none are planned as defaults.

## Unavailable controls

Collaboration controls ship before their logic, so the complete experience can be judged. A control whose behavior is not implemented keeps its final appearance and placement, shows the not-allowed cursor, is marked unavailable for assistive technology, and does nothing when activated. It has no muted color, badge, tooltip, or explanatory copy, because the product does not narrate its own roadmap in the interface. The shared `control-unavailable` utility in [UI foundations](../../architecture/ui-foundations.md) is the only way to mark such a control, so removing it later is a search, not a redesign.

## Open decisions

- Whether AI agents move from Settings > Agents to Settings > Contacts once an agent can act outside Chat.
- Whether a space owner can delegate ownership transfer to administrators.
- Group direct conversations beyond a small fixed size.
