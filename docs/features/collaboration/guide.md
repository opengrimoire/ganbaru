# Sharing with other people

**Status: Partial.** Contacts work today. Sharing items with contacts is implemented in source with physical two-person acceptance pending ([Contacts and invitations](README.md)).

This guide explains sharing in plain terms. [Contacts and invitations](README.md) owns the behavior, and [Collaboration security](../../data/security/collaboration.md) owns what sharing protects and what it cannot.

## How sharing works

There is no Ganbaru account and no company server. Each person keeps their own copy of what is shared, on their own devices, and changes travel between those copies encrypted. You can share a Notes page, a project (with its tasks, pages, and channels), a Chat channel, or a Chat conversation.

Each shared item lives on one of the sharer's computers, called its anchor. Other people's changes reach the item through that computer, so it has to be on, and reachable directly or through a server, for changes to move. Everyone can keep editing while it is off; changes catch up when it is back.

## Before you start

- Both of you need Ganbaru and a display name in Settings > Profile.
- To add each other as contacts without a server, your computers must be on the same home or office network. Across networks, each of you needs a person mailbox.
- Invitations and their answers travel through a person mailbox on a relay, so both of you need one, even on the same network ([Set up a mailbox](#set-up-a-mailbox)).
- When the sharer's vault uses a relay, shared items also travel through it. Without one they move between your computers directly, over the same network or the same VPN, such as [Tailscale](https://tailscale.com), never over a public Internet address.

## Add a contact

1. Open Settings > Contacts. Under **Share your contact**, copy the code, or show the QR code.
2. Send it to the other person any way you like. They choose **Add contact** and paste it.
3. You see their request in Settings > Contacts. Compare the verification code with them out loud or in a message you trust, then choose **Accept**.

A request waits seven days. When you accept, you also choose what the contact may do without asking, for example **Can invite me**.

## Set up a mailbox

A person mailbox is a box on a relay, a [self-hosted server](../../platforms/server/README.md) that you or someone you trust runs, where invitations, answers, and contact requests wait while the other person is offline. The relay cannot read them. Several people can each have a mailbox on the same relay.

If your vault already syncs through a relay and this computer manages the vault, open **Settings > Contacts > Invitations** on your desktop and choose **Use this vault's server** under **Mailbox for invitations**. Then share your contact code again, so contacts who saved your older card can reach your mailbox. Otherwise, use a setup code:

1. Set up the server in relay mode as the [server guide](../../platforms/server/README.md) describes.
2. Print a setup code for the mailbox with `relay setup`. Use a new code, not the one your vault used to add the server.
3. On your desktop, open **Settings > Contacts > Invitations**, paste the code under **Mailbox for invitations**, and choose **Create mailbox**. Then share your contact code again, so contacts who saved your older card can reach your mailbox.

The other person's devices must reach the relay's address, so give it one that works from outside your network ([Reach it from other places](../../platforms/server/README.md#reach-it-from-other-places)). An anchor server holds no mailboxes. A mailbox carries only messages between people. To also carry shared items, the sharer adds the relay to the vault in Settings > Data; each shared item names it in a later sync pass, and the Share dialog says how its changes travel, as far as a pass observed it.

## What others can see

Whoever runs a server your device connects to can see your network address. That includes your own or your organization's relay, the relay of the person whose mailbox you send to, and the relay a shared project uses. People you share a project with see only the local or overlay addresses your devices use to reach each other directly. A VPN or an overlay network such as Tailscale hides your public address from servers.

## Share an item

Open the item's Share entry: in project settings, the Notes page header, or the Chat channel header. Pick a contact and a level: Can view, Can comment, Can edit, or Full access. For someone who is not a contact yet, the dialog offers a one-time code instead. The first time you share, the dialog shows what the item carries before anything leaves your computer.

## Receive an invitation

A received invitation appears in Settings > Contacts, with a notification on desktop. It shows who sent it, whether they are your contact, and their verification code to compare. Choose accept or decline; declining sends nothing, so the sender sees the invitation lapse. An invitation lapses after seven days.

Once you accept, the item appears under **Shared with me** in the project picker of the header breadcrumb, the Chat sidebar, or the Notes home, and fills in as soon as the sharer's anchor computer is on and reachable. Through a server, joining can take a few minutes.

## Remove people or stop sharing

The Share dialog changes a person's level or removes them, and the owner can stop sharing. A removed person keeps what they already received; they just stop getting changes. Stopping a project share waits until items inside it that are shared on their own stop first.
