# Contacts and invitations

Status: Partial. Contacts are implemented. Sharing with contacts is implemented in source, with physical two-person acceptance pending ([collaboration acceptance](../../testing/collaboration.md)).

This document owns the shared model for human collaboration: identity, contacts, invitations, roles, and the places where people and AI agents appear. Feature documents link here instead of repeating it. [Access control](../../data/access-control.md) owns authorization rules. [Sync](../../data/sync.md) owns delivery, encryption, and conflict handling. The [user guide](guide.md) explains sharing for non-technical users.

The current state is:

- **Implemented:** the person identity, the signed contact card, contact requests over the LAN or through the recipient's mailbox, contacts with trust scopes, and blocking.
- **Implemented in source:** the person mailbox on a self-hosted server, sharing, invitations and invitation codes, accepting, declining, and leaving, member access changes and removal, stopping sharing, ownership transfer, and delivery through the sharer's server of either type. Private channels and direct conversations of a shared project are also implemented in source ([Conversations](../chat/conversations.md)). [Collaboration security](../../data/security/collaboration.md) owns what sharing protects.
- **Shareable kinds:** Notes pages, projects, Chat channels, and Chat conversations. Notes folders are not shareable yet.
- **Planned:** the history boundary that starts at acceptance. Every invitation shares the full current content today.
- **Not implemented:** groups, direct conversations outside a shared project, contact pictures, consumption of once permissions, Calendar invitations, and a surface whose picker lists contacts.
- **Android:** only received invitations, their decline, a scope's access list, and agent grants work. Private channels and direct conversations start on one of the person's computers. Everything else answers `desktop_only` ([Android capabilities](../../platforms/android/architecture-and-capabilities.md)).

Outside shared Notes pages, projects, and Chat channels and conversations, AI agents are still the only participants in any space. Controls whose behavior is not implemented keep their final appearance and are inert ([Unavailable controls](#unavailable-controls)).

## Why

Ganbaru already coordinates work between a person and AI agents in channels. Human collaboration adds other people to the same model instead of a second one. One picker and one member list serve people and agents. The only visible difference is that an agent takes the channel's access instead of a role. The flow matches familiar chat and planning apps: pick from contacts, choose a role, done.

## Vocabulary

- **Person:** a human participant with a locally generated identity. The local person is the vault owner described in [Profile](../profile.md).
- **Contact card:** the shareable public identity of a person, as a QR code or a pasteable code.
- **Contact:** a person whose contact card was accepted. Only contacts can send anything to the local person.
- **Trust scope:** what a contact may do unsolicited: invite the local person to shared spaces, or message them directly. Each permission has a duration.
- **Space:** anything a person can be invited to: a group, a project, a channel, a Calendar event, a Notes page or subtree, or a direct conversation.
- **Invitation:** a request to join one space with one role and one history boundary.
- **Role:** a named preset of capabilities for one space, or a custom set.
- **Participant:** a person or AI agent acting in a space through a membership.
- **Agent:** an AI participant owned by exactly one person. See [Agents and coordination](../chat/agents-and-coordination.md).

## Identity and contact cards

A person is a key pair generated on their own device. There is no Ganbaru account, no hosted directory, no username search, and no discovery by email or phone number. The contact card is the only entry point, and a person hands it out deliberately.

The contact card:

- Carries the display name, the optional full name, and the avatar color from Profile, and nothing else from the vault.
- Is signed by the person key, so the app rejects a tampered card.
- Carries the person encryption key, a delivery hint for the vault's coordinator on the LAN, and optionally a mailbox on a self-hosted relay.
- Exists only once the person has a complete display name.

The app refuses names with control, bidirectional, or invisible characters, and shows names from other people in a bidirectional isolate. [People and shared spaces](../../data/sync/people-and-spaces.md#contacts-and-contact-requests) owns the person key and contact request rules.

Settings shows the card as a QR code for phones and a copyable code for desktops. Regenerating the card invalidates the previous one for new contact requests. Existing contacts are unaffected.

The coordinator normally generates the person key, and the key follows the person to their other devices through sync. The card is unavailable on another device until its key copy arrives.

A contact sees only the person's display identity and the content inside spaces they share. Lists and pickers lead with the display name, with the full name on a second line when it differs, and search matches either name. A contact never learns which other spaces, contacts, or devices a person has.

## Contacts and trust

A contact request is the only unsolicited message in the system. It reaches a person only through a card that person handed out. Each member also publishes their signed card in the shared spaces they belong to. So anyone who shares a space with a person can send them a request, under the same limits and blocks. The Chat identity card of a person in a shared project offers the next step: Add contact, Cancel on a request the viewer sent, or Accept and Decline on one they received. It offers nothing once they are a contact or blocked.

A contact request works as follows:

- The recipient sees the sender's display identity and a verification code, and accepts, declines, or blocks.
- The verification code derives from the person key alone, so it stays the same across regenerated cards. It has 16 characters (80 bits), because an attacker can search offline for a colliding key.
- Each person sees their own code under their card. Both sides see the other's code on pending requests.
- Acceptance is mutual: both people become contacts of each other.
- A sent request stays pending for seven days, and the sender can cancel it.
- When no LAN path answers and the card names a mailbox, a desktop leaves the request there. So each person needs a mailbox for an exchange across networks.
- The sender chooses the trust scope for the future contact when sending. The recipient chooses theirs when accepting. Both start from the defaults in Settings > Contacts.

The trust scope has two independent permissions:

- **Can invite me:** the contact may send invitations to shared spaces.
- **Can message me directly:** the contact may start or continue a direct conversation.

Each permission has a duration: until revoked, for a fixed period, or once. An expired permission silently stops delivery until the person renews it. Durations let a person accept one invitation without granting a standing line of communication. Editing a contact's trust restarts a timed grant from the moment of saving.

A person can block anyone known from a contact request or a shared space, whether or not that person is a contact. Blocking:

- Removes them as a contact and rejects everything they send.
- Hides them from pickers.
- Hides what they post in a direct message after the block, while its history stays readable.
- Silences notifications they cause. Their messages in shared channels stay readable.
- Gives them no signal that they were blocked.

Unblocking restores nothing. A former contact needs a new contact request.

Contacts belong to the portable vault and follow the person across their devices. Any device can change contacts, pending requests, and the card. A block on one device wins over an accept made at the same time on another.

## Invitations

An invitation names one space, one role, and one history boundary. The boundary is either the entire retained history of the space or only what happens after acceptance. It applies alike to channel history, page content and comments, task history, and event details. [Notes access](../notes/links-and-collaboration.md#access) requires the same choice.

Sending and receiving invitations needs a person mailbox on a relay for each person, even on one network. Until this vault has one, inviting a person or making a code opens its setup, and nothing is shared.

An invitation goes only to a contact with the invite permission, so the picker never offers strangers. To invite someone who is not a contact yet, exchange contact cards or use a single-use invitation code:

- The code carries the inviter's card. The redeemer's card returns to the inviter, who approves it. Only then can an invitation follow.
- A code offers any level up to Full access, never ownership. Ownership goes only to an existing member, so the owner knows who receives it.
- The desktop that issued a code lists the scope's outstanding codes. It can change the level of an unused code or revoke it until approval.
- A code lives at most one week. A Full access code expires after one day by default, and any other code after one week.

[Codes](../../data/security/collaboration.md#codes) owns the code rules.

The app holds an invitation for review when its sender is not a contact or lacks the invite permission. It drops an invitation from a blocked person.

An invitation is pending until the recipient accepts or declines it, the sender revokes it, or it expires after at most seven days. Both sides see pending invitations: the recipient in Settings > Contacts, the sender in the member list with a pending marker. Declining sends nothing today, so the sender sees the invitation lapse. A decline notice without a reason is planned.

A received invitation shows:

- Whether its sender is a contact, and whether their invitation trust is still in effect.
- The sender's verification code, to compare out of band.
- Whether accepting makes content from before the acceptance readable.

Accepting on one computer brings the item to every device the person syncs, including phones, an always-on server, and devices added later. The private channels and direct messages under the item that list the person come with it.

A desktop shows one system notification for each presented invitation and for each finished join. The rules are:

- Invitation notifications are a portable on or off choice.
- Whether a notice names the scope and the inviter is a device choice that starts off.
- A device announces nothing during a Focus phase until the phase ends.
- Held invitations are never announced.
- Android shows no invitation notifications yet.

Acceptance depends on the space, because consent is given once at the level where it matters:

- **Group and project:** explicit acceptance, with the role and history boundary shown first.
- **Channel:** a project member joins a channel of the project without acceptance, because joining the project was the consent. A person outside the project joins one channel as a guest through an invitation. Removing them from the channel purges it from their devices.
- **Calendar event (planned):** an attendee response, accepted, tentative, or declined, as for imported attendees.
- **Notes page or subtree:** explicit acceptance, like a project invitation scoped to a page.
- **Direct conversation:** no invitation. A conversation exists as soon as a contact with the direct-message permission sends the first message. Each contact in it granted that permission to the person who started it.

## Roles and capabilities

A role is a preset over one capability set. The groups let a person understand a role at a glance. The full matrix opens only for Custom:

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

The controls follow the viewer's level:

- **Shared project:** Can view and Can comment get read-only fields. Can edit changes tasks but not the project structure, and a line says which.
- **Shared Chat channel, or a channel of a shared project:** Can view gets a read-only composer with a line that says why. Can comment and above post.
- **Every level:** personal choices stay editable, such as view settings, starring, and timer music.
- **Refused write:** the app shows a localized reason.

A guest is not a level. A guest is a person whose access covers only the pages or channels they were added to, because each shared item is its own space. A channel guest holds the channel and its timeline, not even the project row. Only the project's owner, on the anchoring device, can share a channel further. This is Partial: guest channels are implemented in source, and the guest's entry for a channel outside any project list is planned. Every device enforces the level, so a modified client cannot exceed it. [Access control](../../data/access-control.md#people-in-spaces) owns the rule.

Every member row shows the role name and a one-line summary of what differs from the default. A custom role is always an edit of a preset.

Access inherits downward, and the broadest grant wins:

- A project that inherits from its group gives each person at least their group access, and can raise it. A project that should be narrower lists its own people instead.
- A project's access is the default for its channels. A channel membership can further restrict history or participation.
- An agent acts within its owner's access and the channel's access level, and never holds management capabilities.

## Agents and people as one model

A person has an identity and access. An agent has an identity and a provider, and the channel sets its access, instructions, and model override. Everything else is shared:

- The same picker lists contacts and agents, and offers to invite a person at the end of the list. A picker lists only the kinds its target can take, so Chat channels list agents and people join through Share. A contact is never added as an agent.
- The access step for a person shows a role preset, a summary line, a history boundary, and Custom. An added agent needs no step, because it takes the channel's access.
- The same member rows, grouped as People and Agents, with the local person first.

An agent executes only on devices of the person who owns it. Other members can mention it and assign it work only when the owner allows assignment from others and the agent runs on an API key that may serve them, not on the owner's subscription. A mention from someone else never widens what the agent may do.

## Where people appear

- **Chat channels:** the channel dialog holds the members and the sharing of a channel in one place, with the shared picker. A member gets a notification only for a message that mentions them or a direct message. Read state stays on each member's own devices. See [Conversations](../chat/conversations.md).
- **Chat sidebar:** no direct messages or contacts entry. Direct messages are planned as a separate tab.
- **Settings > Contacts:** one page for the person's own code, contacts, invitations, blocked people, and the permissions new contacts start with, described below. AI agents stay under Settings > Agents while they are only usable in Chat.
- **Settings > Notifications:** invitation notification settings.
- **Projects:** a Members section in project settings. Task assignee and reviewer pickers offer only active members. See [Projects](../projects/README.md).
- **Calendar (planned):** attendees chosen with the shared picker, next to read-only imported attendees. See [Event editing](../calendar/event-editing.md#meeting-metadata).
- **Notes:** Share on a page and in page and folder menus. A database is shared with the page that holds it. See [Links and collaboration](../notes/links-and-collaboration.md#access).

Settings > Contacts is one page with three sections: Contacts, Invitations, and Permissions for new contacts. The rows below keep this order. Each has a name and a short description, and lists what it holds under it. Every row is always there, except Blocked people. The page appears complete, so nothing moves while the person reads.

Contacts:

- **Your code:** **Show code** opens the person's own code as a QR code and as text, with **Regenerate** and, on desktop, **Save as image**. The page itself never shows the code, so a shared screen leaks nothing.
- **People:** contacts, and sent contact requests that the person can cancel. Search appears only for a long list. **Add contact** opens one dialog that shows the person's own code and takes a code from someone else. The same field accepts a contact code and an invitation code. A phone accepts only contact codes.
- **Blocked people:** each with **Unblock**. This row appears only while someone is blocked, because blocking is rare.

Invitations:

- **Waiting for you:** contact requests, invitations, people who used a code, and ownership offers, each with its answer.
- **Shared with you:** joined items with their join progress, redeemed codes that wait for approval, and ownership offers the person made. A code that was revoked or expired says so instead of waiting.
- **Invitation server (desktop):** the person mailbox. **Set up** opens one dialog, and sharing without a server opens the same dialog over the current one. A desktop with a vault admin key can use the vault's own server, of either type. For a server with a full copy, the dialog first asks for the address that other people reach it at, and shows how to open its port. Any other relay takes a relay setup code. A failure shows its reason and a retry in the same dialog. Settings > Sync shows whether a server with a full copy delivers to other people, and turns it off after it names the shared items that stop. The dialog says that the server's owner can see the network address.

Permissions for new contacts holds the default [trust scope](#contacts-and-trust): one choice for **Can invite me** and one for **Can message me directly**.

Invitations the person sent stay in the Share dialog of the item.

The Members section of project settings holds the people controls of the [Share dialog](#share-dialog):

- Add people invites contacts at a level, capped by what the inviter may grant.
- Each person's row changes their level, removes, withdraws, or leaves, transfers ownership, and sets an end date.
- Invite codes can be made, copied, revoked, or given a new expiry within a week.
- The list shows the people with access, then those not joined yet, then those who lost access, then guests.
- The list shows each guest of the project with the items inside it that were shared with them on their own before the project. Guests of an item shared after the project are not listed yet.

## Share dialog

One Share dialog serves Notes items. Projects show its people controls in their settings, and Chat channels show them in the [channel dialog](../chat/conversations.md#channel-dialog). An avatar stack beside the Share entry shows the first people with access.

The dialog:

- Lists the people with access and their levels. A level granted on a parent shows as inherited.
- Invites a contact at a level, or offers a code for someone who is not a contact yet.
- Leaves agent grants to the settings of the channel or project they belong to ([Agents and coordination](../chat/agents-and-coordination.md)).
- Is a read-only bottom sheet on a phone. Agent grants are the only sharing change a phone can make.

The dialog says why an item cannot be shared from this device, and surfaces hide Share in those cases:

- A kind that is not shareable yet.
- A phone.
- A parent shared with everyone inside it.
- A parent someone else owns, or shared from another computer.

The dialog shows a warning only when delivery needs the person: no server set up, a problem a server reported, or paused sync. Each warning offers its fix in place. A people change that waited too long to take effect stays visible until it takes effect, the person makes it again, or it ages out.

Rows of Notes pages and folders that someone else can access carry a badge: "Shared with N people", "Shared with you", or "Finishing sharing" until the first share reaches the other devices. Chat channel rows carry none; the channel dialog shows who has access.

The Projects and Chat sidebars and the Notes project home carry a "Shared with me" section. It lists the items others share with the person, invitations still joining, and shares whose access ended. Each sidebar lists only the kinds it can open. Rows it cannot open show a short reason. A shared Notes page whose project this device lacks opens with only the shared root, and lists in the home of the first project.

The app decides what a person may do on an item from the same access list. Until that read succeeds, write controls stay closed. A failed read shows its error with a retry. The backend stays the authority.

A Notes page in a shared space opens read-only for a person without edit access:

- Every write control is hidden or inert.
- Comments stay reachable when the person may comment.
- A reader can open toggles and database rows, but cannot edit rows, values, or relations.

## Sharing a whole project

Sharing a project shares its tasks, Notes pages and databases, and channels at once. These stay with each person:

- The working folder's files, private channels, Calendar events, and Focus history.
- The project's Focus playlist, work environment, and blocker choices.
- Task reminders: tasks in a shared project hold none.

Task dates stay, because they are the task's own planning fields. Task activity that names a Calendar event never leaves the device that wrote it, so no space carries a personal event id. A person's own devices do not exchange those rows either, and sharing a project drops the ones recorded while it was personal.

The share publishes the person's Chat agents on the project's roster with no grants, so tasks keep naming them. It removes any other local agent from tasks and person fields, because no other member can use it, and records each removal in task history.

Items inside the project that were shared on their own before join the project:

- The project's people reach it.
- The people it already had keep their own grants, so a guest of one page still reaches only that page.
- A person with their own grant keeps it when they leave or are removed from the project.

A share stays separate when another person owns it, another computer anchors it, or it holds its own shared items.

A share joins only once its anchor accepts the request. The project's members section lists only the shares that did not join, and offers to add each one. A project with a joined share keeps its owner. A device that reaches the project's sharing computer only through the relay does not learn of a joined share yet.

## Stopping sharing

Stopping sharing removes everyone except the owner, withdraws the pending invitations, and revokes the codes. The item then looks like one that was never shared, and the owner can share it again with a new invitation.

Items shared on their own inside a project stay shared with the people added to them directly. People who reached them through the project lose access.

## Safety and privacy

- Nothing is discoverable. Without a handed-out card there is no way to reach a person.
- Removal and revocation stop future reads, context assembly, notifications, and exports immediately, and never rewrite legitimate shared history. They cannot erase copies another person already holds, and the app says so where it matters.
- Removing a person from a project warns when they started private channels there. A channel where they are the only admin keeps its current people.
- Each space has an anchor that orders membership and role changes. Editing never waits for it, and an organization can run it always-on on its own hardware. Offline edits from a removed member that the anchor had not received become late changes, which an admin restores or discards. See [Sync](../../data/sync.md#topology-and-authority).
- Mentions, links, and references identify context and never transfer access, for people exactly as for agents.
- Each person's own planning around a shared project stays theirs: linked Calendar events, Focus runs, and the location of the project folder. Scheduling a shared task leaves it unchanged for everyone.
- Anti-burnout defaults apply to people as to agents. There are no read receipts, typing indicators, or online presence, and none are planned as defaults.

## Unavailable controls

Collaboration controls ship before their logic, so the complete experience can be judged. A control whose behavior is not implemented keeps its final appearance and placement, shows the not-allowed cursor, is marked unavailable for assistive technology, and does nothing. It has no muted color, badge, tooltip, or explanation, because the product does not narrate its roadmap. The shared `control-unavailable` utility in [UI foundations](../../architecture/ui-foundations.md) is the only way to mark such a control, so removing it later is a search. A control that works elsewhere but not on this device or for this person gives its reason instead.

## Open decisions

- Whether AI agents move from Settings > Agents to Settings > Contacts once an agent can act outside Chat.
- Whether a space owner can delegate ownership transfer to administrators.
- Group direct conversations beyond a small fixed size.
