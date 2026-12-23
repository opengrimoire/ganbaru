# Sharing with other people

**Status: Partial.** Contacts work today. Sharing items with contacts is implemented in source, with physical two-person acceptance pending ([Contacts and invitations](README.md)).

This guide explains sharing in plain terms. [Contacts and invitations](README.md) owns the behavior. [Collaboration security](../../data/security/collaboration.md) owns what sharing protects and what it cannot.

## How sharing works

There is no Ganbaru account and no company server. Each person keeps their own copy of what is shared, on their own devices. Changes travel between those copies encrypted. You can share a Notes page, a project with its tasks, pages, and channels, a Chat channel, or a Chat conversation.

Each shared item lives on one of the sharer's computers, called its anchor. Other people's changes reach the item through that computer. So for changes to move, it must be on and reachable, directly or through a server. Everyone can keep editing while it is off, and changes catch up when it is back.

## Before you start

- Both of you need Ganbaru and a display name in Settings > Profile.
- To add each other as contacts without a server, your computers must be on the same home or office network. Across networks, each of you needs a person mailbox.
- Invitations and their answers always travel through a person mailbox on a relay. So both of you need one, even on the same network ([Set up a mailbox](#set-up-a-mailbox)).
- When the sharer's vault uses a relay, or an anchor that delivers to other people, shared items also travel through it. Without either, they move between your computers directly, over the same network or the same VPN, such as [Tailscale](https://tailscale.com). They never move over a public Internet address.

## Add a contact

1. Open Settings > Contacts and choose **Show code**. Let them scan the QR code, or switch to **paste** and copy the code for them.
2. Send it to the other person any way you like. They paste it in their own **Add contact** dialog.
3. You see their request under **Waiting for you** in Settings > Contacts. Compare the verification code with them out loud or in a message you trust, then choose **Accept**.

A request waits seven days. The contact gets the trust you chose for new contacts, which you can change with **Permissions** in the menu on their row.

## Set up a mailbox

A person mailbox is a box on a relay. A relay is a [self-hosted server](../../platforms/server/README.md) that you or someone you trust runs. An anchor server can also run one beside your vault. Invitations, answers, and contact requests wait in the mailbox while the other person is offline. The relay cannot read them. Several people can each have a mailbox on the same relay.

If your vault already has a server and this computer manages the vault:

1. On your desktop, open **Settings > Contacts**.
2. In the **Invitation server** row, choose **Set up**, then **Use this vault's server**. For a server with a full copy, the dialog also asks for its public address and shows how to open one more port ([Deliver to other people](../../platforms/server/README.md#deliver-to-other-people)).
3. Share your contact code again, so contacts who saved your older card can reach your mailbox.

Otherwise, use a setup code:

1. Set up the server in relay mode. **How to get one** in the **Invitation server** dialog shows the steps, and the [server guide](../../platforms/server/README.md) has the details.
2. Print a setup code for the mailbox with `relay setup`. Use a new code, not the one your vault used to add the server.
3. On your desktop, open **Settings > Contacts** and choose **Set up** in the **Invitation server** row. Paste the code and choose **Set up**. Then share your contact code again, so contacts who saved your older card can reach your mailbox.

The other person's devices must reach the relay's address. Give it an address that works from outside your network ([Reach it from other places](../../platforms/server/README.md#reach-it-from-other-places)).

A mailbox carries only messages between people. The vault's own server also carries shared items. With a separate relay, the sharer adds it to the vault in Settings > Sync for that. Each shared item names the relay in a later sync pass. The Share dialog warns when the server has a problem with an item.

## What others can see

Whoever runs a server your device connects to can see your network address. That includes your own or your organization's relay, the relay of the person whose mailbox you send to, and the relay a shared project uses. People you share a project with see only the local or overlay addresses your devices use to reach each other directly. A VPN or an overlay network such as Tailscale hides your public address from servers. If your own server delivers to other people, they learn its public address.

## Share an item

1. Open the item's Share entry: in project settings, the Notes page header, or the people button in the Chat channel header.
2. Pick a contact and a level: Can view, Can comment, Can edit, or Full access.

For someone who is not a contact yet, the dialog offers a one-time code instead. The first time you share, the dialog shows what the item carries before anything leaves your computer.

## Receive an invitation

A received invitation appears under **Waiting for you** in Settings > Contacts, with a notification on desktop. It shows who sent it. If you got an invitation code instead, paste it in **Add contact**. Choose accept or decline. Declining sends nothing, so the sender sees the invitation lapse. An invitation lapses after seven days.

Once you accept, the item appears under **Shared with me** in one of these places: the project picker of the header breadcrumb, the Chat sidebar, or the Notes home. It fills in as soon as the sharer's anchor computer is on and reachable. Through a server, joining can take a few minutes.

## Remove people or stop sharing

The same place changes a person's level or removes them, and the owner can stop sharing. A removed person keeps what they already received, but gets no more changes. After you stop sharing, you can share the item again with a new invitation. Items inside a project that you shared on their own stay shared with their people.
