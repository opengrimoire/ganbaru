# Collaboration acceptance

**Status: Partial.** Automated invitation, join, write rule, removal, and two-person replica tests pass; physical acceptance with two people is pending. Record results in the tables below. The behavior is owned by [Contacts and invitations](../features/collaboration/README.md), the plain-language flow by the [user guide](../features/collaboration/guide.md), and the guarantees by [Collaboration security](../data/security/collaboration.md).

## Required setup

- **A:** a Linux or Windows desktop with Ana's vault. Ana shares, so A anchors her shares.
- **B:** a second desktop with Ben's own vault, independent of A's.
- **P:** the Android 10 phone, linked to B's vault through [device linking](device-linking.md), so it is Ben's second device.
- **C (optional):** a third desktop with a third person's vault. Only rows marked "Needs C" use it.
- **S:** a `ganbaru-server` in relay mode that A and B both reach, set up as the [server guide](../platforms/server/README.md) describes, with two fresh `relay setup` codes, one per mailbox, never the code a vault used to add the server.
- Release builds from the same revision on every device, a complete display name in Settings > Profile on A and B, and at least one detected agent provider on A and B.
- Content on A: a project with tasks, Notes pages, a database, and two channels, a standalone Notes page, a Notes folder, and a second project that stays unshared.

Run the matrix twice and fill one result column per pass:

- **Same network:** A, B, and P on one private LAN.
- **Across networks:** A and B on different networks, both joined to one shared private network such as [Tailscale](https://tailscale.com), with S reachable from both; P stays on B's network.

## Limits that shape the rows

- Invitations, their answers, and code redemptions travel only through person mailboxes on a relay, so both people need a mailbox even on one network. Only the desktop that created a mailbox polls it, and only the desktop that anchors a space issues its invitations and codes.
- The server carries only mailbox messages between people. Shared rows, checkpoints, and files move directly between a member's devices and the sharer's anchor desktop, so across networks they need the shared private network; without it an accepted invitation stays joining until it lapses. No control names a relay on a shared space.
- Android has no mailbox and no collaboration commands beyond listing and declining received invitations, showing who has access and the share summary, and changing agent grants. Everything else answers that it runs on a computer, and Android shows no invitation notifications.
- The released kinds are Notes pages, projects, Chat channels, and Chat conversations. A Chat conversation is shared only as a direct message inside a shared project. Notes folders are not shareable.
- Private channels and direct messages are created by the project's owner on the anchoring desktop, admit people at no more than Can comment, and do not reach the founder's other linked devices yet.
- Groups, Calendar event sharing, the history boundary at acceptance, consumption of once permissions, and direct conversations outside a shared project are not built and have no rows.

## Mailbox and contacts

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CM1 | Before any mailbox exists, open Share on A's standalone page and try to invite anyone. | The invite is refused with "Set up invitations in Contacts first". | | |
| CM2 | On A, open Settings > Contacts > Invitations, paste the first setup code under Mailbox for invitations, and choose Create mailbox. On B, paste the same used code first, then the second code. | Each Invitations tab names the relay once its mailbox exists. The used code is refused on B with the relay message and no mailbox is created from it. | | |
| CM3 | On P, open Settings > Contacts > Invitations. | No mailbox setup is offered on the phone. | | |
| CM4 | After CM2, copy A's contact code. On B choose Add contact and paste it. On A compare the verification code on the request with the one under B's card, then Accept with Can invite me and Can message me directly. Accept the same trust on B. | The request shows on both sides while pending. After acceptance each is the other's contact, the verification codes match the ones under each card, and A appears as a contact on P after its next sync. Across networks the request arrives through the mailbox. | | |

## Invitations

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| IN1 | On A, open Share on the standalone page and invite B at Can view. | The first share shows what the page carries (pages, databases, attachment size, links pointing outside it) before anything is sent. The row badge reads "Finishing sharing", then "Shared with 1 person", and the dialog lists B as not joined yet. | | |
| IN2 | On B, open Settings > Contacts > Invitations > Received and accept the invitation from IN1. | The invitation shows that A is a contact, A's invitation trust, and A's verification code. After acceptance it shows join progress, the page appears under Shared with me in the Notes home with "Shared with you", it fills once A is reachable, and it also reaches P. A's dialog lists B as having access. | | |
| IN3 | On A, invite B to the project at Can edit. On P, open the received invitation and decline it. | P lists the invitation and declines it; accepting is not possible on the phone and says to continue on a computer. B's desktop no longer offers it, and A learns only that it was declined. | | |
| IN4 | On A, invite B to the project again, then withdraw the pending invitation from the project's access view before B answers. | B can no longer accept it, and A's dialog drops the pending row. | | |
| IN5 | On A, create an invitation code from the project's Share dialog. On B, redeem it under Received. On A, open Sent, compare B's verification code, and approve. On B, accept the invitation that follows. | B sees "Waiting for approval". A's Share dialog lists the outstanding code with Revoke, and Sent lists B with the verification code. After approval the invitation reaches B and accepting joins the project. Redeeming the same code again says it was already used, and redeeming one's own code says so. | | |
| IN6 | On A, create a second code and revoke it, then redeem it on B. | The revoked code is refused. | | |
| IN7 | On B, edit A's contact trust to turn off Can invite me. On A, invite B to the second project. | The invitation is held for review on B, shows A's standing, and raises no notification. Restore Can invite me afterwards. | | |

## Levels by kind

Set each level from A's Share dialog and check it on B, and on P where noted.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| LV1 | Page at Can view: on B and P, open the page, try to type, open and close a toggle, and open a database row. | The page is read-only with write controls hidden or inert, toggles open and close on that view only, database rows open with their edits locked, and comments are not offered. | | |
| LV2 | Raise the page to Can comment while B has it open. Comment on a block from its menu and on a text selection. | Commenting becomes available once the change arrives, A sees the comments under Ben's name, and block edits stay locked. | | |
| LV3 | Raise the page to Can edit. On B, edit block text, the title, and a subpage, then try to move, archive, and trash the shared page itself. | Edits inside the page reach A. Moving, archiving, and trashing the shared root are refused or not offered. | | |
| LV4 | Raise the page to Full access. On B, open its Share dialog and try to invite someone or create a code. Needs C for the second part: with C also a member, change C's level from B. | B sees who has access, but inviting and codes are refused, because only the anchoring desktop issues them. The change to C reaches A and C. | | |
| LV5 | Lower the page from Full access to Can view while B has it open. | The page turns read-only on B and P once the change arrives, and B's earlier edits stay. | | |
| LV6 | Project at Can view, then Can comment: on B and P, open tasks, project settings, and a project channel, and change a personal view setting. | Fields are read-only with a line saying why. Personal choices such as view settings and starring stay editable. Can comment can post in the project's channels; Can view cannot. | | |
| LV7 | Project at Can edit: on B, edit and complete a task and assign it to A, then try to rename the project or change a section, status, priority, field, or view. | Task changes reach A, and the assignee picker lists only the project's active members. Project structure stays read-only with a line saying which. | | |
| LV8 | Project at Full access: on B, rename the project, add a section, and create a channel in it. | Every change reaches A. | | |
| LV9 | On A, check the first project share summary and B's copy. | The summary counts tasks, pages, databases, and channels and says that working folder files, private channels, Calendar events, and Focus history stay with each person. B's tasks carry no reminders and its task detail says why. The project appears under Shared with me in B's Projects sidebar. | | |
| LV10 | Channel at Can view, Can comment, then Full access: on B, read, post, then rename, archive, and add a published agent. | Can view reads with a read-only composer. Can comment posts, and A sees Ben's contact name on the messages. Only Full access manages the channel. | | |
| LV11 | On A, open Share on the Notes folder. | The dialog says up front that this kind is not shareable yet and offers no invite. | | |
| LV12 | On P, open Share on the shared project and page. | A bottom sheet shows who has access and says in one sentence to continue on a computer for changes. | | |

## Chat spaces

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CH1 | On A, share one channel of the second, unshared project with B at Can comment, and accept on B. Post from both sides. | The channel is listed under Shared with me in B's Chat sidebar with the project shown as its place, and it opens. B holds no project row and none of the project's other channels; the channel appears in no project list or search, since the guest's entry is planned. Messages flow both ways. | | |
| CH2 | In the project shared with B, create a private channel on A that lists B. Post from both sides, then open the rail on P. | A's header shows a lock and the channel sits in the Private section, never among the project's channels. B and P receive it, B posts, and P cannot create one. The people picker offers B at no more than Can comment. | | |
| CH3 | Needs C: add C to the project, then create a private channel on A that lists only B. | C sees that a private channel exists only through the project's log and never its name, people, or messages. | | |
| CH4 | On A, start a direct message with B from the rail. Open it from B's side, reply, and scroll up through older messages. | Both sides reach the same conversation, with a text-only composer and no agents, reactions, or reply threads. B's row counts A's unread messages and clears only once the newest is in view. With B at Can view the composer is read-only with a reason. | | |

## Agents

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| AG1 | In a channel of the shared project, mention one of A's agents from B before any grant. | B is told to ask the agent's owner to allow it, and no work starts. | | |
| AG2 | In A's Share dialog of the project, let B ask that agent at Ask before commands, then mention it from B with a task that needs a command. | Work on their own is not offered. The agent is published into the space, the work runs on A's desktop only, never above Ask, uses no remembered approval, and waits for A's approval before any command. | | |
| AG3 | Revoke the grant on A, then mention the agent from B again. | The new mention starts no work. The agent stays listed in the space, since there is no unpublish yet. | | |
| AG4 | On P, open Share on the shared project and grant one of Ben's agents to A at Talk only. Mention it from A. | The grant change from the phone is accepted and the work runs on B's desktop, never on P. | | |
| AG5 | Quit the provider on A, or make it unavailable, and mention A's granted agent from B. | No device runs the work while A's provider is not ready. | | |

## Removal, leaving, and stopping

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| RM1 | Take B and P offline. On A, remove B from the project. On B, edit tasks offline, then reconnect B and P. | B's devices learn of the removal on reconnect and purge the project, and Shared with me shows Access ended. Edits B made after the removal never appear as ordinary changes on A; ones the anchor had not received become late changes that A restores or discards. | | |
| RM2 | On A, remove B from the guest channel of CH1. | The channel leaves B's devices and its Shared with me row shows Access ended. | | |
| RM3 | On B, leave the shared page, confirming the prompt. Try Leave on P first. | P refuses and says to use a computer. On B the prompt says a new invitation is needed to come back, the page leaves B and P, and A sees B removed while keeping every row B wrote. | | |
| RM4 | On A, stop sharing the project while a channel inside it is still shared on its own, then stop the channel and the project in that order. | The first attempt is refused with "Stop sharing the items inside it first". Once stopped, no change moves in either direction, every device keeps its rows, and a later edit on B stays on B. | | |
| RM5 | Share a new page with B at Can edit. On A, try Transfer ownership, then give B Full access and offer ownership. Accept on B. | Before Full access the action says "Give Full access first". After B accepts, B is the owner and B's desktop anchors the page, A keeps Full access, and A can no longer stop sharing it. | | |

## Conflicts and offline anchors

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CF1 | Turn A off. On B, edit the shared page and a task, then turn A on. | B's edits wait while A is off and reach A once it is back, with nothing lost on either side. | | |
| CF2 | Disconnect A and B. Both edit the title and the same block's text in a shared page at Can edit, then reconnect. | A card above the page lists each version with its author's name, device, and time on both sides. Choosing one writes it everywhere, keeping every version adds the others as blocks after it, and the replaced text is kept in page history. | | |
| CF3 | Disconnect A and B. On A delete a block that B edits, then reconnect. | B's edit is not lost silently: it is listed under "Recently deleted with unsaved edits" in Settings > Data with Restore and Discard. | | |

## Notifications

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| NT1 | Quit Ganbaru on B, invite B to a new page from A, then start B. | B shows one notification for the invitation, reading "New invitation" with the inviter and item left out, and opening it shows the invitation. Restarting again does not repeat it. | | |
| NT2 | Turn on the content choice in B's invitation notification settings and invite B again. | The notification names A and the item. | | |
| NT3 | Start a Focus phase on B, then invite B. | Nothing is announced until the phase ends. | | |
| NT4 | Accept an invitation on B and wait for the join to finish. | A notification says the item is ready. | | |
| NT5 | In a shared channel, post from A without a mention, then with a mention of Ben, then in the direct message. | B is notified only of the mention and the direct message. | | |
| NT6 | Turn off invitation notifications on B, then invite B. | No device of Ben announces it, and the invitation still arrives. | | |
| NT7 | Invite B while P is in the foreground and in the background. | P shows no invitation notification and lists the invitation in Settings > Contacts. | | |

## Blocking

Run last, since it ends the contact.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| BL1 | On A, block B. From B, send A an invitation and a direct message, then unblock B on A. | B receives no signal of the block, and nothing B sends reaches A. B disappears from A's pickers, and after unblocking B is still not a contact until a new contact request. | | |

## Maintainer record

| Field | Result |
| --- | --- |
| Revision | Not yet recorded |
| Desktop OS and versions | Not yet recorded |
| Android device, OS, and WebView | Not yet recorded |
| Server version and network | Not yet recorded |
| Result | Pending physical run |
| Exceptions | None recorded |

Do not mark this passed from a source-only run or from two vaults on one desktop.
