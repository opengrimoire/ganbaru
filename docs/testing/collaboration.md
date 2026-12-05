# Collaboration acceptance

**Status: Partial.** Automated invitation, join, write rule, removal, and two-person replica tests pass; physical acceptance with two people is pending. Record results in the tables below. The behavior is owned by [Contacts and invitations](../features/collaboration/README.md), the plain-language flow by the [user guide](../features/collaboration/guide.md), and the guarantees by [Collaboration security](../data/security/collaboration.md).

## Required setup

- **A:** a Linux or Windows desktop with Ana's vault, coordinating it. Ana shares, so A anchors her shares.
- **A2:** a second device of Ana (a desktop or an Android device) linked to A's vault through [device linking](device-linking.md). Optional: sharing turns sync on by itself, so only rows that name A2 need it.
- **B:** a second desktop with Ben's own vault, independent of A's, coordinating it.
- **P:** the Android 10 phone, linked to B's vault, so it is Ben's second device. Optional: accepting an invitation turns sync on by itself, so only rows that name P need it.
- **C (optional):** a third desktop with a third person's vault, which needs no second device. Only rows marked "Needs C" use it.
- **S:** a `ganbaru-server` in relay mode that A and B both reach, set up as the [server guide](../platforms/server/README.md) describes, and three `relay setup` codes: one that adds S to A's vault in relay mode, and one per mailbox. A setup code lasts 10 minutes and works once, so print each one just before NW2 and CM2.
- Release builds from the same revision on every device, a complete display name in Settings > Profile on A and B, and at least one detected agent provider on A and B.
- Content on A, each item used only by the rows that name it:
  - **Project 1:** tasks, Notes pages, a database, and two channels; the main shared project.
  - **Project 2:** one channel; only that channel is shared, in CH1.
  - **Page 1:** the main shared page, with a toggle, a subpage, and a database.
  - **Pages 2 to 5:** throwaway standalone pages, Page 2 for CM1, IN3, and IN4, Page 3 for IN7, Page 4 for RM2, and Page 5 for RM3.
  - **Folder 1:** a Notes folder.

Run the matrix twice and fill one result column per pass. Each pass starts from fresh vaults on every device and fresh setup codes, because mailboxes, contacts, shares, and blocks persist:

- **Same network:** every device on one private LAN. Skip NW3, NW4, and NW6, which need the relay to be the only path.
- **Across networks:** A and B on different networks, with no VPN and no forwarded port on either computer, so S is the only path between them; P stays on B's network and A2 on A's. A's vault uses S as its relay, B's vault does not need one. Each change takes up to one relay or mailbox pass to arrive.

Run the sections in order, since later rows build on the state earlier rows leave.

## Limits that shape the rows

- Contact requests are delivered by dialing the address on the recipient's card, and from a desktop through the mailbox on that card when nothing answers there. The answer comes back by the path the request took, and both people need a mailbox for it to come back by mailbox.
- Invitations, their answers, and code redemptions travel only through person mailboxes on a relay, so both people need a mailbox even on one network. Only the desktop that created a mailbox polls it, and only the desktop that anchors a space issues its invitations and codes.
- A shared space uses a relay only when the sharer's vault is on one; its anchor desktop then names that relay on the space by itself. Without one the server carries only mailbox messages, and shared rows, checkpoints, and files move directly between a member's devices and the sharer's anchor desktop, so across networks they need a shared private network; without it an accepted invitation stays joining until it lapses. With a relay a join also confirms through it while the sharer's anchor desktop runs, which takes a few minutes.
- A removed device learns of its removal only over a direct link. Across networks its copy stops updating and stays in place, so in RM5 and RM6 the purge is expected only in the same network pass, and edits A never receives do not become late changes.
- A decline sends nothing, so the inviter sees the invitation lapse. The admission an invitation proposed stays in the space log until a person who manages members removes it, so a second invitation to the same person on the same item is refused until the first is withdrawn.
- Android has no mailbox and no collaboration commands beyond listing and declining received invitations, showing who has access and the share summary, and changing agent grants. Everything else answers that it runs on a computer, and Android shows no invitation notifications.
- The released kinds are Notes pages, projects, Chat channels, and Chat conversations. A Chat conversation is shared only as a direct message inside a shared project. Notes folders are not shareable.
- Private channels and direct messages are created by any project member on their desktop, which anchors them (a private channel needs permission to manage channels), admit people at no more than Can comment, have admins who name the next admin before the last one leaves, and reach every linked device of each listed person once one of their devices holding the person key is in the child. They are spaces inside the project, so the project cannot be stopped or transferred while they exist.
- An agent appears in a shared space only once its owner grants it to someone there.
- Text merging between devices that saved different text while apart is not part of this matrix; CF4 and CF5 cover only unsaved typing in an open page.
- Groups, Calendar event sharing, the history boundary at acceptance, consumption of once permissions, and direct conversations outside a shared project are not built and have no rows.

## Devices and relay

Run NW1 and NW2 first, NW3 and NW4 after IN5, NW5 after CF1, and NW6 in place of RM6 in the across networks pass.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| NW1 | On development vaults, reset the vault and pairing state on A, A2, B, and P, then link A2 to A and P to B again. | Each link completes, and edits on one device of each pair reach the other. | | |
| NW2 | Before A's vault has a server, open Share on a throwaway page on A and share it. Then add S to A's vault with the first setup code and open Share on it again. | The dialog first warns that people elsewhere can't reach the page and offers setting up a server. Once a pass used S, the warning is gone and no connectivity text shows. | | |
| NW3 | Once B joined Project 1, edit one task on A and another on B, and add a page on each. | Both directions arrive with no direct connection, and the join itself confirmed while A was running. | | |
| NW4 | On A, lower B to Can view in Project 1, check it on B, then restore Can edit. | Each access change reaches B through the relay. | | |
| NW5 | Stop S and open Share on Project 1 on A. Press retry, start S again, and press retry. Then pause sync on A. | The dialog names the problem with a retry that stays pending until a pass reports, returns to travelling through the server, and says when sync is paused, with a way to resume it. | | |
| NW6 | On A, remove B from Project 1, wait for a relay pass, then edit a task on A. | B's copy stops updating and the edit never arrives. B keeps what it had already received. | | |

## Mailbox and contacts

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CM1 | Before any mailbox exists, open Share on Page 2 on A and create an invitation code. | The dialog shares Page 2 first, then refuses the code with "Set up invitations in Contacts first". Page 2 stays shared with nobody, which IN3 builds on. | | |
| CM2 | On A, open Settings > Contacts > Invitations, paste the first setup code under Mailbox for invitations, and choose Create mailbox. On B, paste the same used code first, then the second code. | Each Invitations tab names the relay once its mailbox exists. The used code is refused on B with the relay message and no mailbox is created from it. | | |
| CM3 | On P, open Settings > Contacts > Invitations. | No mailbox setup is offered on the phone. | | |
| CM4 | Copy A's contact code. On B choose Add contact and paste it. On A compare the verification code on the request with the one under B's card, then Accept with Can invite me and Can message me directly. Accept the same trust on B. | The request shows on both sides while pending. After acceptance each is the other's contact, the verification codes match the ones under each card, and A appears as a contact on P after its next sync. In the across networks pass the request and its answer travel through the mailboxes. | | |

## Invitations

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| IN1 | On A, open Share on Page 1 and invite B at Can view. | The first share shows what the page carries (pages, databases, attachment size, links pointing outside it) before anything is sent. The row badge reads "Finishing sharing", then "Shared with 1 person", and the dialog lists B as not joined yet. | | |
| IN2 | On B, open Settings > Contacts > Invitations > Received and accept the Page 1 invitation. | The invitation shows that A is a contact, A's invitation trust, and A's verification code. After acceptance it shows join progress, the page appears under Shared with me in the Notes home with "Shared with you", it fills once A is reachable, and it also reaches P. A's dialog lists B as having access. | | |
| IN3 | On A, invite B to Page 2 at Can edit. On P, open the received invitation and decline it. | P lists the invitation and declines it; accepting is not possible on the phone and says to continue on a computer. B's desktop no longer offers it. A's dialog keeps B pending until the invitation lapses, since a decline sends nothing. | | |
| IN4 | On A, invite B to Page 2 again. Then withdraw the pending invitation from the dialog, invite B again, and withdraw that one before B answers. | The second invitation is refused while the first stays pending. After the first withdrawal a new invitation is issued; after the second, B can no longer accept it and A's dialog drops the pending row. | | |
| IN5 | On A, open Share on Project 1 and create an invitation code at Can edit. On B, redeem it under Received. On A, open Sent, compare B's verification code, and approve. On B, accept the invitation that follows. | The first share summary counts tasks, pages, databases, and channels and says that working folder files, private channels, Calendar events, and Focus history stay with each person. B sees "Waiting for approval". A's Share dialog lists the outstanding code with Revoke, and Sent lists B with the verification code. After approval the invitation reaches B, accepting joins the project, and it appears under Shared with me in B's project picker, then on P within a few passes, and a task edited on P reaches A. B's tasks carry no reminders and the task detail says why. Redeeming the same code again on B before approval says it was already used, and redeeming one's own code on A says so. | | |
| IN6 | On A, create a second code for Project 1 and revoke it, then redeem it on B. | Nothing appears under A's Sent, and B is told the code was revoked instead of waiting for approval. | | |
| IN7 | On B, edit A's contact trust to turn off Can invite me. On A, invite B to Page 3. | The invitation is held on B and raises no notification. Restore Can invite me afterwards. | | |

## Chat spaces

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CH1 | On A, share Project 2's channel with B at Can comment, and accept on B. Post from both sides. | The channel is listed under Shared with me in B's Chat sidebar with Project 2 shown as its place, and it opens. B holds no Project 2 row; the channel appears in no project list or search, since the guest's entry is planned. Messages flow both ways, and A sees Ben's contact name on them. | | |
| CH2 | In Project 1, create a private channel on A that lists B. Post from both sides, then open the rail on P. | A's header shows a lock and the channel sits with a lock after the project's channels in the Channels section. B and P receive it, B posts, and P cannot create one. The people picker offers B at no more than Can comment. | | |
| CH3 | Needs C: add C to Project 1, then create a private channel on A that lists only B. | C sees that a private channel exists only through the project's log and never its name, people, or messages. | | |
| CH4 | On A, start a direct message with B from Project 1's rail. Open it from B's side, reply, and scroll up through older messages. | Both sides reach the same conversation; an emoji, an attached image, and a long pasted text arrive on the other side, messages from the other person offer a reaction and Copy, and there are no agents or reply threads. A `#` link to a Project 1 channel, task, or Notes page posted from A opens it on B with its current title, and a link to CH2's private channel is not offered. B's row counts A's unread messages and clears only once the newest is in view. A message A schedules in it shows nothing on B until it posts at its time, with its attachment. | | |
| CH5 | In CH1's channel and in CH4's direct message, edit one of A's messages on A, then delete another, in the channel one that has a reply thread. On B, open the more actions menu of one of A's messages. | B shows the new text marked edited, then "Message deleted" in place of the deleted one with its text, links, and attachments gone and its reply thread still reachable. B is offered no Edit or Delete on A's messages, and editing a message that started agent work starts none. | | |
| CH6 | In CH1's channel and in CH4's direct message, react to one of A's messages on both A and B with the same emoji and with a second one, then remove B's from B. Delete the message on A. | Each chip counts the people who left it on both sides, and hovering it names them by contact name; B's removal reaches A while A's reaction stays, and B has no way to add or remove a reaction in A's name. Once deleted, the message shows no reactions on either side and takes none. | | |
| CH7 | In CH1's channel on A, type `@` and mention B, then mention B in CH4's direct message. | The `@` picker lists A, B, and the channel's agents in the channel and only A and B in the direct message, by contact name. B sees each mention highlighted and gets a notification; the channel post opens a reply thread, and neither starts agent work. | | |
| CH8 | Same network, no relay. On B, start a direct message with A from Project 1's rail and send a message, then reply on A. | B's computer hosts the conversation: A receives it and B gets the reply over the local network alone, with no relay configured on either side. | | |
| CH9 | Needs C. On B, create a private channel listing A and C. Try Leave channel on B, name C as the next admin, then on C remove A from the channel. | B cannot leave without naming C; after B leaves, C's dialog marks C as admin, C's computer hosts the channel, and A loses the channel. | | |
| CH10 | Needs C. On B, create a private channel listing nobody, choose Leave channel, and name C. Create another listing nobody, choose Leave channel, then Delete channel and confirm. | C joins the first channel as its admin and its computer hosts it once B left; the second channel stops being shared and moves to B's archived channels. | | |
| CH11 | With B's desktop closed, start a direct message with A from Project 1's rail on P, then open B's desktop. Close B's desktop again, start a private channel listing A on P, and discard it before reopening B's desktop. | P lists the first as starting until B's desktop creates it, then as created until it arrives, and the conversation replaces the start; the discarded one is never created. | | |

## Levels by kind

Set each level from A's Share dialog and check it on B, and on P where noted.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| LV1 | Page 1 at Can view: on B and P, open the page, try to type, open and close a toggle, and open a database row. | The page is read-only with write controls hidden or inert, toggles open and close on that view only, database rows open with their edits locked, and comments are not offered. | | |
| LV2 | Raise Page 1 to Can comment while B has it open. Comment on a block from its menu and on a text selection. | Commenting becomes available once the change arrives, A sees the comments under Ben's name, and block edits stay locked. | | |
| LV3 | Raise Page 1 to Can edit. On B, edit block text, the title, and the subpage, then try to move, archive, and trash Page 1 itself. | Edits inside the page reach A. Moving, archiving, and trashing the shared root are refused or not offered. | | |
| LV4 | Raise Page 1 to Full access. On B, open its Share dialog and try to invite someone or create a code. Needs C for the second part: with C also a member of Page 1, change C's level from B. | B sees who has access. Invite and codes are hidden, and the dialog says "Invite people from the computer that shared this", because only the anchoring desktop issues them. The change to C reaches A and C. | | |
| LV5 | Lower Page 1 from Full access to Can view while B has it open. | The page turns read-only on B and P once the change arrives, and B's earlier edits stay. | | |
| LV6 | Project 1 at Can view, then Can comment: on B and P, open tasks, project settings, and a project channel, and change a personal view setting. | Fields are read-only with a line saying why. Personal choices such as view settings and starring stay editable. Can comment can post in the project's channels. At Can view the channel composer is read-only. | | |
| LV7 | Project 1 at Can edit: on B, edit and complete a task and assign it to A, then try to rename the project or change a section, status, priority, field, or view. | Task changes reach A, and the assignee picker lists only the project's active members. Project structure stays read-only, with a line naming sections, statuses, priorities, and fields. | | |
| LV8 | Project 1 at Full access: on B, rename the project, add a section, and create a channel in it. Lower it back to Can edit afterwards. | Every change reaches A. | | |
| LV9 | CH1's channel at Can view, Can edit, then Full access: on B, read, post, then rename and archive it. | Can view reads with a read-only composer. Can edit posts like Can comment and adds nothing on a channel. Only Full access manages the channel. Restore Can comment and unarchive it afterwards. | | |
| LV10 | On A, open Share on Folder 1. | The dialog says up front "This item can't be shared" and offers no invite. | | |
| LV11 | On P, open Share on Project 1 and Page 1. | A bottom sheet shows who has access and says in one sentence to continue on a computer for changes. | | |

## Agents

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| AG1 | Before any grant, try to mention one of A's agents from B in a Project 1 channel. | None of A's agents is offered, since none is published in the space, and no work starts. | | |
| AG2 | In A's Share dialog of Project 1, let B ask that agent at Ask before commands, then mention it from B with a task that needs a command. | Work on their own is not offered. The agent is published into the space, the work runs on A's desktop only, never above Ask, uses no remembered approval, and waits for A's approval before any command. | | |
| AG3 | Revoke the grant on A, then mention the agent from B again. | The agent stays listed in the space, since there is no unpublish yet. B is told to ask Ana to allow their agent here, and no work starts. | | |
| AG4 | On P, open Share on Project 1 and grant one of Ben's agents to A at Talk only. Mention it from A. | The grant change from the phone is accepted and the work runs on B's desktop, never on P. | | |
| AG5 | Grant A's agent to B again, quit the provider on A or make it unavailable, and mention the agent from B. | No device runs the work while A's provider is not ready. No automated test covers this; record what B is shown. | | |

## Conflicts and offline anchors

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CF1 | Raise Page 1 back to Can edit. Turn A off, edit its subpage and a Project 1 task on B, then turn A on. | B's edits wait while A is off and reach A once it is back, with nothing lost on either side. | | |
| CF2 | Disconnect A and B. Both edit the title and the same block's text in Page 1, then reconnect. | A card above the page lists each version with its author's name, device, and time on both sides. Choosing one writes it everywhere, keeping every version adds the others as blocks after it, and the replaced text is kept in page history. | | |
| CF3 | Disconnect A and B. On A delete a block of Page 1 that B edits, then reconnect. | B's edit is not lost silently: it is listed under "Recently deleted with unsaved edits" in Settings > Data & sync with Restore and Discard. | | |
| CF4 | Open the same paragraph of Page 1 on A and B, connected. On A keep typing at its end without pausing while B changes its first word and saves. Repeat with a device of the same person (A and A2). | A keeps the caret and its typing, the block ends with both changes on every device, and no choice is shown. If A saved before B's change arrived, the two saves conflict and the card of CF2 is correct, so repeat the row. | | |
| CF5 | Repeat CF4 with both sides changing the same word. | The block on A shows both texts with Use your text, Use saved text, and Keep both. Choosing one saves it, and the replaced text is in page history. | | |

## Notifications

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| NT1 | Quit Ganbaru on B, invite B to a new page from A, then start B. | B shows one notification for the invitation, reading "New invitation" with the inviter and item left out, and opening it shows the invitation. Restarting again does not repeat it. | | |
| NT2 | Turn on the content choice in B's invitation notification settings and invite B to another new page. | The notification names A and the item. | | |
| NT3 | Start a Focus phase on B, then invite B to another new page. | Nothing is announced until the phase ends. | | |
| NT4 | Accept one of these invitations on B and wait for the join to finish. | A notification says the item is ready. | | |
| NT5 | In a Project 1 channel, post from A without a mention, then with a mention of Ben, then in CH4's direct message. | B is notified only of the mention and the direct message. | | |
| NT6 | Turn off invitation notifications on B, then invite B to another new page. | No device of Ben announces it, and the invitation still arrives. | | |
| NT7 | Invite B to another new page while P is in the foreground, and again while it is in the background. | P shows no invitation notification and lists the invitations in Settings > Contacts. | | |

## Removal, leaving, and stopping

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| RM1 | On A, try to stop sharing Project 1, then try to transfer its ownership. | Both are refused with "Stop sharing the items inside it first", since CH2's private channel and CH4's direct message are spaces inside it. | | |
| RM2 | Share Page 4 with B at Can edit and accept on B. On A, stop sharing it, then edit it on B. | Once stopped, no change moves in either direction, every device keeps its rows, and the edit on B stays on B. | | |
| RM3 | Share Page 5 with B at Can edit and accept on B. On A, try Transfer ownership, then give B Full access and offer ownership. Accept on B. | Before Full access the action says "Give Full access first". After B accepts, B is the owner and B's desktop anchors the page, A keeps Full access, and A can no longer stop sharing it. | | |
| RM4 | On B, leave Page 1, confirming the prompt. Try Leave on P first. | P refuses and says to use a computer. On B the prompt says a new invitation is needed to come back, the page leaves B and P, and A sees B removed while keeping every row B wrote. | | |
| RM5 | On A, remove B from CH1's channel. | The channel leaves B's devices and its row leaves Shared with me. | | |
| RM6 | Take B and P offline. On A, remove B from Project 1. On B, edit tasks offline, then reconnect B and P. | B's devices learn of the removal on reconnect and purge the project, and its row leaves Shared with me. Edits B made after the removal never appear as ordinary changes on A; ones the anchor had not received become late changes that A restores or discards. | | |

## Blocking

Run last, since it ends the contact.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| BL1 | On A, block B. From B, share a new page of Ben's with A, then unblock B on A. | B receives no signal of the block, and nothing B sends reaches A. B disappears from A's pickers, and after unblocking B is still not a contact until a new contact request. | | |
| BL2 | After BL1, with B still in a project A shares but no longer a contact, open B's identity card in that project's Chat on A and block B. From B, send A a direct message and mention A in a channel, then unblock B from the card. | The card offers Block, then Unblock with no Message while B is blocked. The direct message stays listed, marked blocked, with no unread count, its history before the block, a line offering Unblock in place of the composer, and not the new message; nothing notifies A, and B's channel message stays readable. Unblocking restores the composer and shows the new message, and B is not in A's contact list. | | |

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
| BL3 | After BL2, with B unblocked and still in a project A shares, open B's identity card in that project's Chat on A and choose Add contact. On B, open A's identity card in the same project, then accept there. | A's card shows the request as sent with Cancel. B's card for A shows Accept and Decline, and the request also appears in B's Settings > Contacts. After accepting, both cards offer no contact action and each person is in the other's contact list with the trust defaults. | | |
