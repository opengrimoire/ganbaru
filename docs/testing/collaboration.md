# Collaboration acceptance

**Status: Partial.** Automated invitation, join, write rule, removal, and two-person replica tests pass. Physical acceptance with two people is pending. Record results in the tables below. [Contacts and invitations](../features/collaboration/README.md) owns the behavior, the [user guide](../features/collaboration/guide.md) owns the plain-language flow, and [Collaboration security](../data/security/collaboration.md) owns the guarantees.

## Required setup

- **A:** a Linux or Windows desktop with Ana's vault, coordinating it. A anchors Ana's shares.
- **A2:** a second device of Ana, desktop or Android, enrolled in A's vault through [device sync](device-sync.md). Only rows that name A2 need it.
- **B:** a second desktop with Ben's own vault, independent of A's, coordinating it.
- **P:** the Android 10 phone, enrolled in B's vault as Ben's second device. Only rows that name P need it.
- **C (optional):** a third desktop with a third person's vault. Only rows marked "Needs C" use it.
- **S:** a `ganbaru-server` in relay mode that A and B both reach. Set it up as the [server guide](../platforms/server/README.md) describes.
- Three `relay setup` codes from S: one adds S to A's vault in relay mode, and one per mailbox. A code lasts 10 minutes and works once. Print each one just before NW2 and CM2.
- Release builds from the same revision on every device.
- A complete display name in Settings > Profile on A and B.
- At least one detected agent provider on A and B.
- Content on A:
  - **Project 1:** the main shared project, with tasks, Notes pages, a database, and two channels.
  - **Project 2:** one channel, shared alone in CH1.
  - **Page 1:** the main shared page, with a toggle, a subpage, and a database.
  - **Pages 2 to 5:** throwaway standalone pages. Page 2 is for CM1, IN3, and IN4, Page 3 for IN7, Page 4 for RM2, and Page 5 for RM3.
  - **Folder 1:** a Notes folder.

Run the matrix twice, and fill one result column per pass. Start each pass from fresh vaults and fresh setup codes, because mailboxes, contacts, shares, and blocks persist.

- **Same network:** every device is on one private LAN. Skip NW3, NW4, and NW6.
- **Server with a full copy (optional third pass):** run the across networks pass again with S in anchor mode. It needs only the setup code for B's mailbox, from a separate relay. Do SV1 after NW2, and SV2 at the end.
- **Across networks:** A and B are on different networks, with no VPN and no forwarded port. S is the only path between them. P stays on B's network and A2 on A's. A's vault uses S as its relay. Each change takes up to one relay or mailbox pass to arrive.

Run the sections in order. Later rows build on the state of earlier rows.

## Limits that shape the rows

- A contact request goes to the recipient's card address, else to the mailbox on that card. The answer returns the same way, so an answer by mailbox needs a mailbox for both people.
- Invitations, answers, and code redemptions travel only through person mailboxes on a relay, even on one network. Only the desktop that created a mailbox polls it. Only the anchor desktop of a space issues its invitations and codes.
- A shared space uses a relay only when the sharer's vault is on one, or on an anchor server that delivers to other people. Without one, shared data moves directly between devices, so across networks without a shared private network a join stays pending until it lapses. With one, a join confirms in a few minutes while the anchor desktop runs.
- A removed device learns of its removal only over a direct link. Across networks, its copy stops updating and stays in place. In RM5 and RM6, expect the purge only in the same network pass.
- A decline sends nothing, so the inviter sees the invitation lapse. The app refuses a second invitation to the same person and item until the first is withdrawn.
- Android has no mailbox and no invitation notifications. It can only list and decline invitations, show access, and change agent grants.
- Notes folders are not shareable. A Chat conversation is shared only as a direct message inside a shared project.
- Any project member creates private channels and direct messages on their desktop, which anchors them. A private channel needs permission to manage channels. They admit people at no more than Can comment. The last admin names the next one before leaving.
- They reach a listed person's devices once one device that holds the person key is in them. They are spaces inside the project, so the project cannot be stopped or transferred while they exist.
- An agent appears in a shared space only once its owner grants it to someone there.
- CF4 and CF5 cover only unsaved typing in an open page, not text merging after offline saves.
- Groups, Calendar event sharing, the history boundary at acceptance, consumption of once permissions, and direct conversations outside a shared project are not built. They have no rows.

## Devices and relay

Run NW1 and NW2 first, NW3 and NW4 after IN5, NW5 after CF1, and NW6 in place of RM6 in the across networks pass.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| NW1 | On development vaults, reset the vault and pairing state on A, A2, B, and P. Add A2 to A and P to B again. | Each enrollment completes. Edits on one device of each pair reach the other. | | |
| NW2 | Before A's vault has a server, share a throwaway page on A. Add S to A's vault with the first setup code. Open Share on the page again. | First, the dialog warns that people elsewhere can't reach the page and offers to set up a server. After a pass used S, no warning or connectivity text shows. | | |
| NW3 | After B joined Project 1, edit one task on A and another on B. Add a page on each. | Both directions arrive with no direct connection. The join confirmed while A was running. | | |
| NW4 | On A, lower B to Can view in Project 1. Check it on B, then restore Can edit. | Each access change reaches B through the relay. | | |
| NW5 | Stop S and open Share on Project 1 on A. Press retry. Start S and press retry. Pause sync on A. | The dialog names the problem, with a retry that stays pending until a pass reports. Then it returns to travelling through the server. Paused sync shows with a resume action. | | |
| NW6 | On A, remove B from Project 1, wait for a relay pass, then edit a task on A. | B's copy stops updating and keeps what it had. The edit never arrives. | | |

## Server with a full copy

These rows need S in anchor mode, added to A's vault with an `anchor setup` code. [Deliver to other people](../platforms/server/README.md#deliver-to-other-people) has the server steps.

| ID | Steps | Expected | Result |
| --- | --- | --- | --- |
| SV1 | On A, open Settings > Contacts and choose Set up in the Invitation server row. Choose Use this vault's server before port 43824 is open, then open it and retry. | The dialog says that nothing answers at the address. After the retry, the row names the server. Settings > Sync shows that the server delivers to other people. P and A2 keep syncing. | |
| SV2 | On A, open the server in Settings > Sync and choose Stop delivering to other people. Edit Project 1 on A. Turn the delivery on again in Settings > Contacts. | The question names the shared items. The edit reaches A2 but not B. After the delivery is on again, the edit reaches B with no new invitation. | |

`cargo test --locked -p ganbaru-server --test companion` runs the separation checks on Linux. Two people sharing beside a real server process is an ignored test, because it needs a built server binary:

```sh
cargo build --locked -p ganbaru-server
GANBARU_SERVER_BINARY="$PWD/target/debug/ganbaru-server" cargo test --locked -p ganbaru-sync-replica --lib -- --test-threads=1 --ignored a_share_lives_beside
```

## Mailbox and contacts

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CM1 | Before any mailbox exists, open Share on Page 2 on A. Create an invitation code. | The dialog shares Page 2, then refuses the code with "Set up an invitation server first". **Set up** opens the server dialog over it. Page 2 stays shared with nobody. | | |
| CM2 | On A, open Settings > Contacts and choose Set up in the Invitation server row. Paste the first setup code and choose Set up. On B, paste the same used code, then the second code. | Each Invitation server row names the relay once its mailbox exists. B refuses the used code with the relay message and creates no mailbox. | | |
| CM3 | On P, open Settings > Contacts. | The phone has no Invitation server row. | | |
| CM4 | On B, choose Add contact and paste A's contact code. On A, compare the request's verification code with B's card. Accept with Can invite me and Can message me directly. Accept the same trust on B. | The request shows on both sides while pending. Then each is the other's contact, and the codes match. A appears as a contact on P after its next sync. Across networks, the request and its answer travel through the mailboxes. | | |

## Invitations

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| IN1 | On A, open Share on Page 1 and invite B at Can view. | Before sending, the dialog summarizes the page's pages, databases, attachment size, and outside links. The badge reads "Finishing sharing", then "Shared with 1 person". B shows as not joined. | | |
| IN2 | On B, open Settings > Contacts. Accept the Page 1 invitation under Waiting for you. | The invitation shows who sent it. After the answer it moves to Shared with you with its join progress. The page appears under Shared with me in Notes home with "Shared with you", and fills once A is reachable, also on P. A's dialog lists B as having access. | | |
| IN3 | On A, invite B to Page 2 at Can edit. On P, open the received invitation and decline it. | P declines it, cannot accept it, and says to continue on a computer. B's desktop no longer offers it. A keeps B pending until the invitation lapses. | | |
| IN4 | On A, invite B to Page 2 again. Withdraw the pending invitation. Invite B again, and withdraw it before B answers. | The second invitation is refused while the first is pending. After the first withdrawal, a new invitation goes out. After the second, B cannot accept and A drops the row. | | |
| IN5 | On A, open Share on Project 1 and create an invitation code at Can edit. On B, paste it in Add contact, then paste it again. On A, paste the same code in Add contact. On A, under Waiting for you, compare B's verification code, and approve. On B, accept the invitation. | Before the code, the members section lists only A as owner. B sees "Waiting for approval". The second redemption on B says the code was already used, and the one on A says it is your own code. A's dialog lists the code with Revoke, and Waiting for you lists B with the verification code. After acceptance, the project appears under Shared with me on B, then on P. A task edited on P reaches A. B's tasks carry no reminders, and the task detail says why. | | |
| IN6 | On A, create a second code for Project 1 and revoke it. Redeem it on B. | Nothing appears under A's Waiting for you. B is told the code was revoked. | | |
| IN7 | On B, turn off Can invite me in A's contact trust. On A, invite B to Page 3. Then restore Can invite me. | B holds the invitation and raises no notification. | | |

## Chat spaces

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CH1 | On A, share Project 2's channel with B at Can comment. Accept on B. Post from both sides. | B's Chat sidebar lists the channel under Shared with me, with Project 2 as its place, and it opens. B gets no Project 2 row, and the channel is in no project list or search. Messages flow both ways, with Ben's contact name on A. | | |
| CH2 | In Project 1, create a private channel on A that lists B. Post from both sides. Open the rail on P. | A's header shows a lock, and the channel sits with a lock after the project's channels. B and P receive it, and B posts. P cannot create one. The people picker caps B at Can comment. | | |
| CH3 | Needs C: add C to Project 1. Create a private channel on A that lists only B. | C learns that a private channel exists only through the project's log. C never sees the channel's name, people, or messages. | | |
| CH4 | On A, start a direct message with B from Project 1's rail. Open it on B, reply, and scroll up through older messages. | Both sides reach the same conversation. An emoji, an image, and a long pasted text arrive. Other people's messages offer a reaction and Copy; there are no agents or reply threads. A `#` link to a Project 1 item opens it on B with its current title; CH2's channel is not offered. B's row counts A's unread messages and clears only once the newest is in view. A scheduled message shows on B only at its time, with its attachment. | | |
| CH5 | In CH1's channel and CH4's direct message, edit one of A's messages on A. Delete another; in the channel, delete one with a reply thread. On B, open the more actions menu of one of A's messages. | B shows the new text marked edited, and "Message deleted" with no content but a reachable reply thread. B gets no Edit or Delete on A's messages. Editing a message that started agent work starts no work. | | |
| CH6 | In CH1's channel and CH4's direct message, react to one of A's messages on A and on B. Use the same emoji, then a second one. Remove B's reaction on B. Delete the message on A. | Each chip counts its people on both sides, and hover names them by contact name. B's removal reaches A, and A's reaction stays. B cannot react in A's name. The deleted message shows and takes no reactions. | | |
| CH7 | In CH1's channel on A, type `@` and mention B. Mention B in CH4's direct message. | The channel picker lists A, B, and the channel's agents; the direct message picker lists only A and B. Both use contact names. B sees each mention highlighted, with a notification. The channel post opens a reply thread. Neither starts agent work. | | |
| CH8 | Same network, no relay. On B, start a direct message with A from Project 1's rail and send a message. Reply on A. | B's computer hosts the conversation. Both messages arrive over the local network alone. | | |
| CH9 | Needs C. On B, create a private channel listing A and C. Try Leave channel on B. Name C as the next admin. On C, remove A from the channel. | B cannot leave without naming C. After B leaves, C is admin and C's computer hosts the channel. A loses the channel. | | |
| CH10 | Needs C. On B, create a private channel listing nobody. Choose Leave channel and name C. Create another listing nobody. Choose Leave channel, then Delete channel, and confirm. | C becomes admin of the first channel, and C's computer hosts it. The second stops being shared and moves to B's archived channels. | | |
| CH11 | Close B's desktop. On P, start a direct message with A from Project 1's rail. Open B's desktop, then close it. On P, start a private channel listing A, and discard it. Reopen B's desktop. | P shows the first as starting until B's desktop creates it, then as created until it arrives. The conversation then replaces it. The discarded one is never created. | | |
| CH12 | Needs C in Project 1. In an open channel, post from A, B, and C. On A, open the channel's edit dialog, turn Private on, and keep only B. Post again from A and B. | B keeps the channel and every message, with a lock. The channel leaves C's sidebar, and C gets none of the new messages. A and B still see C's name on C's earlier messages. | | |

## Levels by kind

Set each level from A's Share dialog and check it on B, and on P where noted.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| LV1 | Page 1 at Can view: on B and P, open the page and try to type. Open and close a toggle. Open a database row. | The page is read-only, with write controls hidden or inert. Toggles change on that view only. Database rows open locked. Comments are not offered. | | |
| LV2 | Raise Page 1 to Can comment while B has it open. Comment on a block from its menu and on a text selection. | Commenting becomes available once the change arrives. A sees the comments under Ben's name. Block edits stay locked. | | |
| LV3 | Raise Page 1 to Can edit. On B, edit block text, the title, and the subpage. Try to move, archive, and trash Page 1. | Edits inside the page reach A. Moving, archiving, and trashing the shared root are refused or not offered. | | |
| LV4 | Raise Page 1 to Full access. On B, open its Share dialog and try to invite someone or create a code. Needs C for the second part: with C a member of Page 1, change C's level from B. | B sees who has access. Invite and codes are hidden, with "Invite people from the computer that shared this". The change to C reaches A and C. | | |
| LV5 | Lower Page 1 to Can view while B has it open. | The page turns read-only on B and P once the change arrives. B's earlier edits stay. | | |
| LV6 | Project 1 at Can view, then Can comment: on B and P, open tasks, project settings, and a project channel. Change a personal view setting. | Fields are read-only, with a line saying why. View settings and starring stay editable. Can view shows a read-only channel composer; Can comment can post. | | |
| LV7 | Project 1 at Can edit: on B, edit and complete a task, and assign it to A. Try to rename the project or change a section, status, priority, field, or view. | Task changes reach A. The assignee picker lists only active members. Project structure stays read-only, with a line naming what is locked. | | |
| LV8 | Project 1 at Full access: on B, rename the project, add a section, and create a channel. Then lower it to Can edit. | Every change reaches A. | | |
| LV9 | CH1's channel at Can view, Can edit, then Full access: on B, read, post, then rename and archive it. Then restore Can comment and unarchive it. | Can view reads with a read-only composer. Can edit posts like Can comment. Only Full access manages the channel. | | |
| LV10 | On A, open Share on Folder 1. | The dialog says "This item can't be shared" and offers no invite. | | |
| LV11 | On P, open Share on Project 1 and Page 1. | A bottom sheet shows who has access and says to continue on a computer for changes. | | |

## Agents

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| AG1 | Before any grant, try to mention one of A's agents from B in a Project 1 channel. | None of A's agents is offered. No work starts. | | |
| AG2 | In A's Share dialog of Project 1, let B ask that agent at Ask before commands. From B, mention it with a task that needs a command. | Work on their own is not offered. The agent appears in the space. The work runs on A's desktop only, never above Ask, with no remembered approval. It waits for A's approval before any command. | | |
| AG3 | Revoke the grant on A. Mention the agent from B again. | The agent stays listed. B is told to ask Ana to allow their agent here. No work starts. | | |
| AG4 | On P, open Share on Project 1. Grant one of Ben's agents to A at Talk only. Mention it from A. | The phone's grant change is accepted. The work runs on B's desktop, never on P. | | |
| AG5 | Grant A's agent to B again. Quit the provider on A or make it unavailable. Mention the agent from B. | No device runs the work. No automated test covers this, so record what B is shown. | | |

## Conflicts and offline anchors

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| CF1 | Raise Page 1 to Can edit. Turn A off. On B, edit Page 1's subpage and a Project 1 task. Turn A on. | B's edits wait and reach A once it is back. Nothing is lost. | | |
| CF2 | Disconnect A and B. On both, edit the title and the same block's text in Page 1. Reconnect. | On both sides, a card above the page lists each version with author, device, and time. Choosing one writes it everywhere. Keeping every version adds the others as blocks after it. Page history keeps the replaced text. | | |
| CF3 | Disconnect A and B. On A, delete a block of Page 1 that B edits. Reconnect. | Settings > Sync lists B's edit under "Recently deleted with unsaved edits", with Restore and Discard. | | |
| CF4 | Connect A and B, and open the same paragraph of Page 1 on both. On A, keep typing at its end. Meanwhile, on B, change its first word and save. Repeat with A and A2. | A keeps the caret and its typing. The block ends with both changes on every device, with no choice shown. If A saved before B's change arrived, the CF2 card is correct; repeat the row. | | |
| CF5 | Repeat CF4 with both sides changing the same word. | The block on A shows both texts with Use your text, Use saved text, and Keep both. Choosing one saves it. Page history keeps the replaced text. | | |

## Notifications

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| NT1 | Quit Ganbaru on B. From A, invite B to a new page. Start B. | B shows one "New invitation" notification without inviter or item. Opening it shows the invitation. Another restart does not repeat it. | | |
| NT2 | Turn on the content choice in B's invitation notification settings. Invite B to another new page. | The notification names A and the item. | | |
| NT3 | Start a Focus phase on B, then invite B to another new page. | Nothing is announced until the phase ends. | | |
| NT4 | Accept one of these invitations on B and wait for the join. | A notification says the item is ready. | | |
| NT5 | In a Project 1 channel, post from A without a mention, then with a mention of Ben. Post in CH4's direct message. | B is notified only of the mention and the direct message. | | |
| NT6 | Turn off invitation notifications on B. Invite B to another new page. | No device of Ben announces it. The invitation still arrives. | | |
| NT7 | Invite B to another new page while P is in the foreground, then in the background. | P shows no notification. P lists the invitations in Settings > Contacts. | | |

## Removal, leaving, and stopping

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| RM1 | On A, try to transfer the ownership of Project 1. | It is refused with "Items inside it are shared on their own". | | |
| RM2 | Share Page 4 with B at Can edit, and accept on B. On A, stop sharing it. Edit it on B. On A, share it with B again. | After the stop, no change moves in either direction, every device keeps its rows, and A's page shows no badge or other person. The new invitation gives B access again. | | |
| RM3 | Share Page 5 with B at Can edit, and accept on B. On A, try Transfer ownership. Give B Full access and offer ownership. Accept on B. | Before Full access, the action says "Give Full access first". After acceptance, B owns the page and B's desktop anchors it. A keeps Full access and cannot stop sharing it. | | |
| RM4 | Try Leave on P. Then, on B, leave Page 1 and confirm. | P refuses and says to use a computer. B's prompt says a new invitation is needed to come back. The page leaves B and P. A sees B removed and keeps every row B wrote. | | |
| RM5 | On A, remove B from CH1's channel. | The channel leaves B's devices and Shared with me. | | |
| RM6 | Take B and P offline. On A, remove B from Project 1. On B, edit tasks offline. Reconnect B and P. | B's devices purge the project on reconnect, and its row leaves Shared with me. B's edits after the removal never appear as ordinary changes on A. Edits the anchor had not received become late changes that A restores or discards. | | |

## Blocking

Run last, since it ends the contact.

| ID | Steps | Expected | Same network | Across networks |
| --- | --- | --- | --- | --- |
| BL1 | On A, block B. From B, share a new page with A. Unblock B on A. | B gets no sign of the block. Nothing B sends reaches A. B leaves A's pickers. After unblocking, B is not a contact until a new request. | | |
| BL2 | B is still in a project A shares but is no longer a contact. On A, open B's identity card in that project's Chat and block B. From B, send A a direct message and mention A in a channel. Unblock B from the card. | The card offers Block, then Unblock and no Message. The direct message stays listed and marked blocked, with its earlier history and no unread count. An Unblock line replaces the composer, and B's new message is hidden without a notification. B's channel message stays readable. Unblocking restores the composer and shows the message. B is not in A's contact list. | | |
| BL3 | On A, open B's identity card in that project's Chat and choose Add contact. On B, open A's card in the same project and accept. | A's card shows the request as sent, with Cancel. B's card shows Accept and Decline, and the request also appears in B's Settings > Contacts. After acceptance, neither card offers a contact action. Each is in the other's contact list with the trust defaults. | | |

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
