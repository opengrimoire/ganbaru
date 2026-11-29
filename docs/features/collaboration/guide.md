# Sharing with other people

**Status: Partial.** Contacts work today. Sharing items with contacts is implemented in source with physical two-person acceptance pending, and inviting needs a person mailbox that the app cannot create yet ([Contacts and invitations](README.md)).

This guide explains sharing in plain terms. [Contacts and invitations](README.md) owns the behavior, and [Collaboration security](../../data/security/collaboration.md) owns what sharing protects and what it cannot.

## How sharing works

There is no Ganbaru account and no company server. Each person keeps their own copy of what is shared, on their own devices, and changes travel between those copies encrypted. You can share a Notes page, a project (with its tasks, pages, and channels), a Chat channel, or a Chat conversation.

Each shared item lives on one of the sharer's computers, called its anchor. Other people's changes reach the item through that computer, so it has to be on, and reachable, for changes to move. Everyone can keep editing while it is off; changes catch up when it is back.

## Before you start

- Both of you need Ganbaru and a display name in Settings > Profile.
- To add each other as contacts without a server, your computers must be on the same home or office network.
- Shared items move between your computers directly, over the same network or the same VPN, such as [Tailscale](https://tailscale.com), never over a public Internet address.

## Add a contact (no server needed)

1. Open Settings > Contacts. Under **Share your contact**, copy the code, or show the QR code.
2. Send it to the other person any way you like. They choose **Add contact** and paste it.
3. You see their request in Settings > Contacts. Compare the verification code with them out loud or in a message you trust, then choose **Accept**.

A request waits seven days. When you accept, you also choose what the contact may do without asking, for example **Can invite me**.

## Share an item

Sending an invitation needs a person mailbox on your computer, and the app has no control to create one yet, so the steps below do not work from the app today.

Open the item's Share entry: in project settings, the Notes page header, or the Chat channel header. Pick a contact and a level: Can view, Can comment, Can edit, or Full access. For someone who is not a contact yet, the dialog offers a one-time code instead. The first time you share, the dialog shows what the item carries before anything leaves your computer.

## Add a server for always-on delivery and a mailbox

A [self-hosted server](../../platforms/server/README.md) in relay mode holds a person mailbox: a box on a machine you control where invitations, answers, and contact requests wait while the other person is offline. The relay cannot read them.

1. Set up the server in relay mode as the [server guide](../../platforms/server/README.md) describes.
2. Print a setup code for the mailbox with `relay setup`. Use a new code, not the one your vault used to add the server.
3. Give that code to Ganbaru. The app can use it, but the control is not in Contacts yet.

The other person's devices must reach your relay's address, so give it an address that works from outside your network ([Reach it from other places](../../platforms/server/README.md#reach-it-from-other-places)). An anchor server holds no mailboxes, so use a relay for this. Today the server carries only mailbox messages between people; shared items still move directly to the sharer's anchor computer.

## Remove people or stop sharing

The Share dialog changes a person's level or removes them, and the owner can stop sharing. A removed person keeps what they already received; they just stop getting changes. Stopping a project share waits until items inside it that are shared on their own stop first.
