# Collaboration acceptance

**Status: Partial.** Automated invitation, join, write rule, removal, and two-person replica tests pass. Physical acceptance with two people is pending. Record results in the tables below. [Contacts and invitations](../features/collaboration/README.md) owns the behavior, the [user guide](../features/collaboration/guide.md) owns the plain-language flow, and [Collaboration security](../data/security/collaboration.md) owns the guarantees.

## Required setup

- **A:** a Linux or Windows desktop with Ana's vault, coordinating it. Ana shares, so A anchors her shares.
- **A2:** a second device of Ana, desktop or Android, enrolled in A's vault through [device sync](device-sync.md). Optional: sharing turns sync on by itself, so only rows that name A2 need it.
- **B:** a second desktop with Ben's own vault, independent of A's, coordinating it.
- **P:** the Android 10 phone, enrolled in B's vault as Ben's second device. Optional: accepting an invitation turns sync on by itself, so only rows that name P need it.
- **C (optional):** a third desktop with a third person's vault. It needs no second device. Only rows marked "Needs C" use it.
- **S:** a `ganbaru-server` in relay mode that A and B both reach. Set it up as the [server guide](../platforms/server/README.md) describes.
- Three `relay setup` codes from S: one adds S to A's vault in relay mode, and one per mailbox. A setup code lasts 10 minutes and works once. Print each one just before NW2 and CM2.
- Release builds from the same revision on every device.
- A complete display name in Settings > Profile on A and B.
- At least one detected agent provider on A and B.
- Content on A. Only the rows that name an item use it:
  - **Project 1:** the main shared project, with tasks, Notes pages, a database, and two channels.
  - **Project 2:** one channel. Only that channel is shared, in CH1.
  - **Page 1:** the main shared page, with a toggle, a subpage, and a database.
  - **Pages 2 to 5:** throwaway standalone pages. Page 2 is for CM1, IN3, and IN4, Page 3 for IN7, Page 4 for RM2, and Page 5 for RM3.
  - **Folder 1:** a Notes folder.

Run the matrix twice, and fill one result column per pass. Start each pass from fresh vaults on every device and fresh setup codes, because mailboxes, contacts, shares, and blocks persist.

- **Same network:** every device is on one private LAN. Skip NW3, NW4, and NW6, which need the relay as the only path.
- **Across networks:** A and B are on different networks, with no VPN and no forwarded port on either computer. S is the only path between them. P stays on B's network and A2 on A's. A's vault uses S as its relay; B's vault does not need one. Each change takes up to one relay or mailbox pass to arrive.

Run the sections in order. Later rows build on the state that earlier rows leave.

## Limits that shape the rows

- A contact request goes to the address on the recipient's card. When nothing answers there, a desktop sends it through the mailbox on that card. The answer comes back by the path the request took. An answer by mailbox needs a mailbox for both people.
- Invitations, their answers, and code redemptions travel only through person mailboxes on a relay. Both people need a mailbox, even on one network. Only the desktop that created a mailbox polls it. Only the desktop that anchors a space issues its invitations and codes.
- A shared space uses a relay only when the sharer's vault is on one. The anchor desktop then names that relay on the space by itself.
  - Without a relay, the server carries only mailbox messages. Shared rows, checkpoints, and files move directly between a member's devices and the sharer's anchor desktop. Across networks they need a shared private network. Without one, an accepted invitation stays joining until it lapses.
  - With a relay, a join also confirms through it while the sharer's anchor desktop runs. This takes a few minutes.
- A removed device learns of its removal only over a direct link. Across networks, its copy stops updating and stays in place. So in RM5 and RM6, expect the purge only in the same network pass. Edits that A never receives do not become late changes.
- A decline sends nothing, so the inviter sees the invitation lapse. The proposed admission stays in the space log until a person who manages members removes it. So the app refuses a second invitation to the same person on the same item until the first is withdrawn.
- Android has no mailbox. Its only collaboration commands are these:
  - List and decline received invitations.
  - Show who has access and the share summary.
  - Change agent grants.
- On Android, every other collaboration command answers that it runs on a computer. Android shows no invitation notifications.
- The released kinds are Notes pages, projects, Chat channels, and Chat conversations. A Chat conversation is shared only as a direct message inside a shared project. Notes folders are not shareable.
- Private channels and direct messages follow these rules:
  - Any project member creates them on their desktop, which anchors them. A private channel needs permission to manage channels.
  - They admit people at no more than Can comment.
  - Their admins name the next admin before the last one leaves.
  - They reach every device of each listed person once one device that holds the person key is in the child.
  - They are spaces inside the project, so the project cannot be stopped or transferred while they exist.
- An agent appears in a shared space only once its owner grants it to someone there.
- This matrix does not cover text merging between devices that saved different text while apart. CF4 and CF5 cover only unsaved typing in an open page.
- Groups, Calendar event sharing, the history boundary at acceptance, consumption of once permissions, and direct conversations outside a shared project are not built. They have no rows.

## Devices and relay

Run NW1 and NW2 first, NW3 and NW4 after IN5, NW5 after CF1, and NW6 in place of RM6 in the across networks pass.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| NW1 | On development vaults, reset the vault and pairing state on A, A2, B, and P. Add A2 to A and P to B again. | Each enrollment completes. Edits on one device of each pair reach the other. | | |
| NW2 | Before A's vault has a server, open Share on a throwaway page on A and share it. Add S to A's vault with the first setup code. Open Share on the page again. | First, the dialog warns that people elsewhere can't reach the page and offers to set up a server. Once a pass used S, the warning is gone and no connectivity text shows. | | |
| NW3 | After B joined Project 1, edit one task on A and another on B. Add a page on each. | Both directions arrive with no direct connection. The join itself confirmed while A was running. | | |
| NW4 | On A, lower B to Can view in Project 1. Check it on B, then restore Can edit. | Each access change reaches B through the relay. | | |
| NW5 | Stop S and open Share on Project 1 on A. Press retry. Start S again and press retry. Then pause sync on A. | The dialog names the problem, with a retry that stays pending until a pass reports. Then it returns to travelling through the server. When sync is paused, it says so and offers a way to resume. | | |
| NW6 | On A, remove B from Project 1, wait for a relay pass, then edit a task on A. | B's copy stops updating and the edit never arrives. B keeps what it had already received. | | |

## Mailbox and contacts

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CM1 | Before any mailbox exists, open Share on Page 2 on A. Create an invitation code. | The dialog shares Page 2 first, then refuses the code with "Set up invitations in Contacts first". Page 2 stays shared with nobody. IN3 builds on this. | | |
| CM2 | On A, open Settings > Contacts > Invitations. Paste the first setup code under Mailbox for invitations, and choose Create mailbox. On B, paste the same used code first, then the second code. | Each Invitations tab names the relay once its mailbox exists. B refuses the used code with the relay message and creates no mailbox from it. | | |
| CM3 | On P, open Settings > Contacts > Invitations. | The phone offers no mailbox setup. | | |
| CM4 | Copy A's contact code. On B, choose Add contact and paste it. On A, compare the verification code on the request with the one under B's card. Accept with Can invite me and Can message me directly. Accept the same trust on B. | The request shows on both sides while pending. After acceptance, each is the other's contact. The verification codes match the ones under each card. A appears as a contact on P after its next sync. In the across networks pass, the request and its answer travel through the mailboxes. | | |

## Invitations

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| IN1 | On A, open Share on Page 1 and invite B at Can view. | Before anything is sent, the first share shows what the page carries: pages, databases, attachment size, and links pointing outside it. The row badge reads "Finishing sharing", then "Shared with 1 person". The dialog lists B as not joined yet. | | |
| IN2 | On B, open Settings > Contacts > Invitations > Received. Accept the Page 1 invitation. | The invitation shows that A is a contact, A's invitation trust, and A's verification code. After acceptance it shows join progress. The page appears under Shared with me in the Notes home with "Shared with you". It fills once A is reachable, and it also reaches P. A's dialog lists B as having access. | | |
| IN3 | On A, invite B to Page 2 at Can edit. On P, open the received invitation and decline it. | P lists the invitation and declines it. The phone cannot accept it and says to continue on a computer. B's desktop no longer offers it. A decline sends nothing, so A's dialog keeps B pending until the invitation lapses. | | |
| IN4 | On A, invite B to Page 2 again. Withdraw the pending invitation from the dialog. Invite B again, and withdraw that one before B answers. | The app refuses the second invitation while the first stays pending. After the first withdrawal, a new invitation is issued. After the second, B can no longer accept it, and A's dialog drops the pending row. | | |
| IN5 | On A, open Share on Project 1 and create an invitation code at Can edit. On B, redeem it under Received. On A, open Sent, compare B's verification code, and approve. On B, accept the invitation that follows. | The first share summary counts tasks, pages, databases, and channels. It says that working folder files, private channels, Calendar events, and Focus history stay with each person. B sees "Waiting for approval". A's Share dialog lists the outstanding code with Revoke. Sent lists B with the verification code. After approval, the invitation reaches B. Accepting joins the project. It appears under Shared with me in B's project picker, then on P within a few passes. A task edited on P reaches A. B's tasks carry no reminders, and the task detail says why. Redeeming the same code again on B before approval says it was already used. Redeeming one's own code on A says so. | | |
| IN6 | On A, create a second code for Project 1 and revoke it. Redeem it on B. | Nothing appears under A's Sent. B is told the code was revoked, instead of waiting for approval. | | |
| IN7 | On B, edit A's contact trust to turn off Can invite me. On A, invite B to Page 3. After you check the result, restore Can invite me. | B holds the invitation and raises no notification. | | |

## Chat spaces

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CH1 | On A, share Project 2's channel with B at Can comment. Accept on B. Post from both sides. | B's Chat sidebar lists the channel under Shared with me, with Project 2 as its place, and it opens. B holds no Project 2 row. The guest's entry is planned, so the channel appears in no project list or search. Messages flow both ways, and A sees Ben's contact name on them. | | |
| CH2 | In Project 1, create a private channel on A that lists B. Post from both sides. Open the rail on P. | A's header shows a lock. In the Channels section, the channel sits with a lock after the project's channels. B and P receive it, and B posts. P cannot create one. The people picker offers B at no more than Can comment. | | |
| CH3 | Needs C: add C to Project 1. Create a private channel on A that lists only B. | C learns that a private channel exists only through the project's log. C never sees its name, people, or messages. | | |
| CH4 | On A, start a direct message with B from Project 1's rail. Open it from B's side, reply, and scroll up through older messages. | Both sides reach the same conversation. An emoji, an attached image, and a long pasted text arrive on the other side. Messages from the other person offer a reaction and Copy. There are no agents or reply threads. A `#` link from A to a Project 1 channel, task, or Notes page opens it on B with its current title. A link to CH2's private channel is not offered. B's row counts A's unread messages and clears only once the newest is in view. A message that A schedules there shows nothing on B until it posts at its time, with its attachment. | | |
| CH5 | In CH1's channel and in CH4's direct message, edit one of A's messages on A. Delete another; in the channel, delete one that has a reply thread. On B, open the more actions menu of one of A's messages. | B shows the new text marked edited. B shows "Message deleted" in place of the deleted one: its text, links, and attachments are gone, and its reply thread is still reachable. B is offered no Edit or Delete on A's messages. Editing a message that started agent work starts no work. | | |
| CH6 | In CH1's channel and in CH4's direct message, react to one of A's messages on A and on B. Use the same emoji, then a second one. Remove B's reaction on B. Delete the message on A. | Each chip counts the people who left it, on both sides. Hovering a chip names them by contact name. B's removal reaches A, and A's reaction stays. B cannot add or remove a reaction in A's name. Once deleted, the message shows no reactions on either side and takes none. | | |
| CH7 | In CH1's channel on A, type `@` and mention B. Mention B in CH4's direct message. | In the channel, the `@` picker lists A, B, and the channel's agents. In the direct message it lists only A and B. Both use contact names. B sees each mention highlighted and gets a notification. The channel post opens a reply thread. Neither starts agent work. | | |
| CH8 | Same network, no relay. On B, start a direct message with A from Project 1's rail and send a message. Reply on A. | B's computer hosts the conversation. A receives it, and B gets the reply over the local network alone. Neither side has a relay configured. | | |
| CH9 | Needs C. On B, create a private channel listing A and C. Try Leave channel on B. Name C as the next admin. On C, remove A from the channel. | B cannot leave without naming C. After B leaves, C's dialog marks C as admin, and C's computer hosts the channel. A loses the channel. | | |
| CH10 | Needs C. On B, create a private channel listing nobody. Choose Leave channel and name C. Create another listing nobody. Choose Leave channel, then Delete channel, and confirm. | Once B left, C joins the first channel as its admin, and C's computer hosts it. The second channel stops being shared and moves to B's archived channels. | | |
| CH11 | Close B's desktop. On P, start a direct message with A from Project 1's rail. Open B's desktop. Close it again. On P, start a private channel listing A, and discard it. Reopen B's desktop. | P lists the first as starting until B's desktop creates it, then as created until it arrives. The conversation then replaces the start. The discarded one is never created. | | |

## Levels by kind

Set each level from A's Share dialog and check it on B, and on P where noted.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| LV1 | Page 1 at Can view: on B and P, open the page and try to type. Open and close a toggle. Open a database row. | The page is read-only, with write controls hidden or inert. Toggles open and close on that view only. Database rows open with their edits locked. Comments are not offered. | | |
| LV2 | Raise Page 1 to Can comment while B has it open. Comment on a block from its menu and on a text selection. | Commenting becomes available once the change arrives. A sees the comments under Ben's name. Block edits stay locked. | | |
| LV3 | Raise Page 1 to Can edit. On B, edit block text, the title, and the subpage. Try to move, archive, and trash Page 1 itself. | Edits inside the page reach A. Moving, archiving, and trashing the shared root are refused or not offered. | | |
| LV4 | Raise Page 1 to Full access. On B, open its Share dialog and try to invite someone or create a code. Second part, needs C: with C also a member of Page 1, change C's level from B. | B sees who has access. Invite and codes are hidden, and the dialog says "Invite people from the computer that shared this". Only the anchoring desktop issues them. The change to C reaches A and C. | | |
| LV5 | Lower Page 1 from Full access to Can view while B has it open. | The page turns read-only on B and P once the change arrives. B's earlier edits stay. | | |
| LV6 | Project 1 at Can view, then Can comment: on B and P, open tasks, project settings, and a project channel. Change a personal view setting. | Fields are read-only, with a line saying why. Personal choices such as view settings and starring stay editable. Can comment can post in the project's channels. At Can view, the channel composer is read-only. | | |
| LV7 | Project 1 at Can edit: on B, edit and complete a task, and assign it to A. Try to rename the project or change a section, status, priority, field, or view. | Task changes reach A. The assignee picker lists only the project's active members. Project structure stays read-only, with a line naming sections, statuses, priorities, and fields. | | |
| LV8 | Project 1 at Full access: on B, rename the project, add a section, and create a channel in it. Afterwards, lower it back to Can edit. | Every change reaches A. | | |
| LV9 | CH1's channel at Can view, Can edit, then Full access: on B, read, post, then rename and archive it. After you check the result, restore Can comment and unarchive it. | Can view reads, with a read-only composer. Can edit posts like Can comment and adds nothing on a channel. Only Full access manages the channel. | | |
| LV10 | On A, open Share on Folder 1. | The dialog says up front "This item can't be shared" and offers no invite. | | |
| LV11 | On P, open Share on Project 1 and Page 1. | A bottom sheet shows who has access and says in one sentence to continue on a computer for changes. | | |

## Agents

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| AG1 | Before any grant, try to mention one of A's agents from B in a Project 1 channel. | None of A's agents is offered, since none is published in the space. No work starts. | | |
| AG2 | In A's Share dialog of Project 1, let B ask that agent at Ask before commands. From B, mention it with a task that needs a command. | Work on their own is not offered. The agent is published into the space. The work runs on A's desktop only, never above Ask, and uses no remembered approval. It waits for A's approval before any command. | | |
| AG3 | Revoke the grant on A. Mention the agent from B again. | There is no unpublish yet, so the agent stays listed in the space. B is told to ask Ana to allow their agent here. No work starts. | | |
| AG4 | On P, open Share on Project 1. Grant one of Ben's agents to A at Talk only. Mention it from A. | The phone's grant change is accepted. The work runs on B's desktop, never on P. | | |
| AG5 | Grant A's agent to B again. Quit the provider on A or make it unavailable. Mention the agent from B. | No device runs the work while A's provider is not ready. No automated test covers this, so record what B is shown. | | |

## Conflicts and offline anchors

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CF1 | Raise Page 1 back to Can edit. Turn A off. On B, edit Page 1's subpage and a Project 1 task. Turn A on. | B's edits wait while A is off and reach A once it is back. Nothing is lost on either side. | | |
| CF2 | Disconnect A and B. On both, edit the title and the same block's text in Page 1. Reconnect. | On both sides, a card above the page lists each version with its author's name, device, and time. Choosing one writes it everywhere. Keeping every version adds the others as blocks after it. Page history keeps the replaced text. | | |
| CF3 | Disconnect A and B. On A, delete a block of Page 1 that B edits. Reconnect. | B's edit is not lost silently. Settings > Sync lists it under "Recently deleted with unsaved edits", with Restore and Discard. | | |
| CF4 | Connect A and B, and open the same paragraph of Page 1 on both. On A, keep typing at its end without pausing. Meanwhile, on B, change its first word and save. Repeat with two devices of the same person, A and A2. | A keeps the caret and its typing. The block ends with both changes on every device, and no choice is shown. If A saved before B's change arrived, the two saves conflict and the card of CF2 is correct. In that case, repeat the row. | | |
| CF5 | Repeat CF4 with both sides changing the same word. | The block on A shows both texts with Use your text, Use saved text, and Keep both. Choosing one saves it. Page history keeps the replaced text. | | |

## Notifications

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| NT1 | Quit Ganbaru on B. From A, invite B to a new page. Start B. | B shows one notification for the invitation. It reads "New invitation" and leaves out the inviter and item. Opening it shows the invitation. Another restart does not repeat it. | | |
| NT2 | Turn on the content choice in B's invitation notification settings. Invite B to another new page. | The notification names A and the item. | | |
| NT3 | Start a Focus phase on B, then invite B to another new page. | Nothing is announced until the phase ends. | | |
| NT4 | Accept one of these invitations on B and wait for the join to finish. | A notification says the item is ready. | | |
| NT5 | In a Project 1 channel, post from A without a mention. Post again with a mention of Ben. Post in CH4's direct message. | B is notified only of the mention and the direct message. | | |
| NT6 | Turn off invitation notifications on B. Invite B to another new page. | No device of Ben announces it. The invitation still arrives. | | |
| NT7 | Invite B to another new page while P is in the foreground. Repeat while P is in the background. | P shows no invitation notification. P lists the invitations in Settings > Contacts. | | |

## Removal, leaving, and stopping

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| RM1 | On A, try to stop sharing Project 1. Try to transfer its ownership. | Both are refused with "Stop sharing the items inside it first". CH2's private channel and CH4's direct message are spaces inside it. | | |
| RM2 | Share Page 4 with B at Can edit, and accept on B. On A, stop sharing it. Edit it on B. | Once stopped, no change moves in either direction. Every device keeps its rows. The edit on B stays on B. | | |
| RM3 | Share Page 5 with B at Can edit, and accept on B. On A, try Transfer ownership. Give B Full access and offer ownership. Accept on B. | Before Full access, the action says "Give Full access first". After B accepts, B is the owner and B's desktop anchors the page. A keeps Full access and can no longer stop sharing it. | | |
| RM4 | First, try Leave on P. Then, on B, leave Page 1 and confirm the prompt. | P refuses and says to use a computer. On B, the prompt says a new invitation is needed to come back. The page leaves B and P. A sees B removed and keeps every row B wrote. | | |
| RM5 | On A, remove B from CH1's channel. | The channel leaves B's devices, and its row leaves Shared with me. | | |
| RM6 | Take B and P offline. On A, remove B from Project 1. On B, edit tasks offline. Reconnect B and P. | B's devices learn of the removal on reconnect and purge the project. Its row leaves Shared with me. Edits that B made after the removal never appear as ordinary changes on A. Edits the anchor had not received become late changes that A restores or discards. | | |

## Blocking

Run last, since it ends the contact.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| BL1 | On A, block B. From B, share a new page of Ben's with A. Unblock B on A. | B receives no signal of the block. Nothing B sends reaches A. B disappears from A's pickers. After unblocking, B is still not a contact until a new contact request. | | |
| BL2 | After BL1, B is still in a project A shares but is no longer a contact. On A, open B's identity card in that project's Chat and block B. From B, send A a direct message and mention A in a channel. Unblock B from the card. | The card offers Block. While B is blocked, it offers Unblock and no Message. The direct message stays listed and marked blocked. It has no unread count and keeps its history before the block. A line offering Unblock replaces the composer, and the new message does not show. Nothing notifies A. B's channel message stays readable. Unblocking restores the composer and shows the new message. B is not in A's contact list. | | |
| BL3 | After BL2, B is unblocked and still in a project A shares. On A, open B's identity card in that project's Chat and choose Add contact. On B, open A's identity card in the same project and accept there. | A's card shows the request as sent, with Cancel. B's card for A shows Accept and Decline. The request also appears in B's Settings > Contacts. After accepting, both cards offer no contact action. Each person is in the other's contact list with the trust defaults. | | |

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
