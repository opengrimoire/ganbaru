# Self-hosted server

**Status: Implemented in source.** The optional `ganbaru-server` program runs on a machine you control. Relay mode, anchor mode, and their Settings exist; physical acceptance is pending.

This is the setup guide. Every step is a command you can paste, so you can also give this page to an AI assistant. The app shows the same steps in Settings > Sync, under **Add device** > **a server**. It first asks who owns the server: **You** makes it an anchor and **A VPS provider** makes it a relay. Then it asks how you want to install it and, for your own server, where you need your devices to sync. It shows the commands for your answers. The app calls them **Server with a full copy** and **Encrypted server**, and it calls the device with the anchor role the **main device**. [Sync](../../data/sync.md) owns the behavior, and [Network and privacy](../../data/security/network-and-privacy.md) owns the security boundary.

## Do you need a server?

| Your devices | What to do |
| --- | --- |
| On the same network | Nothing. Enrolled devices find each other. |
| In different places, and a computer of the vault is usually on | Put every device on the same VPN (see [Reach it from other places](#reach-it-from-other-places)). Ganbaru reaches VPN addresses like local ones, with no server. |
| Rarely online at the same time, or no computer stays on | Run a server. It also lets a new computer join the vault with only a code. |

## Anchor or relay

Pick one mode per server, and one server per vault.

**Anchor.** Recommended on hardware you own, such as a home server, NAS, or old PC.

- It is a full, always-on copy of the vault.
- It keeps every device syncing while your computers are off, and it takes the anchor role.
- A new computer or phone can [join through it](#adding-a-device-through-the-server).
- It can also [deliver to other people](#deliver-to-other-people), so you need no second server for Contacts.
- It holds the vault keys and can read the whole vault. Encryption does not protect the vault from that machine.

**Relay.** Use it on a rented server.

- It stores encrypted changes until your devices pick them up.
- It cannot read them. It sees only sizes, timing, and opaque ids.
- It keeps at most 2 GiB per vault, for 90 days (`--quota-mib`, `--max-age-days`). [Shared spaces](#shared-spaces) share this quota.

## What you need

- A Linux machine that stays on, x86_64 or 64-bit ARM. A relay fits the smallest rented server. An anchor needs disk space for the whole vault.
- TCP port 43823, reachable from your devices through a VPN or a forwarded port. You need no domain or certificate, because devices pin the server's certificate.
- No TLS-terminating proxy in front of the server. Plain TCP forwarding is fine.
- An open port in the machine's firewall. The command below opens it in `ufw` or `firewalld`, and it does nothing on a machine without them. Docker usually opens published ports by itself.
- The same version as your app. Ganbaru updates itself, so let the server update too ([Updates](#updates)).

Below, `<address>` is an address your devices can reach. You can replace `anchor` with `relay`. `ganbaru-server help` lists every command. `ganbaru-server licenses` prints the licenses of the server and of the software in it.

This command opens the port on the server:

```sh
sudo sh -c 'if command -v ufw >/dev/null; then ufw allow 43823/tcp; fi; if command -v firewall-cmd >/dev/null; then firewall-cmd --permanent --add-port=43823/tcp && firewall-cmd --reload; fi'
```

On hardware you own, this command prints the server's address on your network. It reads the local routing table and sends nothing:

```sh
ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p'
```

That address works only at home. To sync from other places too, use a VPN or public address ([Reach it from other places](#reach-it-from-other-places)). With NetBird, `netbird status --ipv4` prints the address. With Tailscale, use `tailscale ip -4`. For a rented server, use the public address that the VPS provider shows.

## Run it with Podman

Use Podman 4.9 or later. It runs the server without root and updates it automatically.

Podman 5 is better for a server that the Internet can reach. Podman 4.9 hides the address of each device, so all connections share the limits meant for one address.

1. Create the data folder and the service file:

   ```sh
   mkdir -p -m 700 ~/ganbaru-server ~/.config/containers/systemd
   cat > ~/.config/containers/systemd/ganbaru-server.container <<'EOF'
   [Container]
   ContainerName=ganbaru-server
   Image=ghcr.io/opengrimoire/ganbaru-server:latest
   Exec=anchor
   PublishPort=43823:43823
   Volume=%h/ganbaru-server:/data:Z
   UserNS=keep-id:uid=65532,gid=65532
   AutoUpdate=registry

   [Service]
   Restart=always

   [Install]
   WantedBy=default.target
   EOF
   ```

2. Start the server, keep it running after you log out, and turn on daily updates:

   ```sh
   systemctl --user daemon-reload
   systemctl --user start ganbaru-server
   sudo loginctl enable-linger "$USER"
   systemctl --user enable --now podman-auto-update.timer
   ```

3. Print a setup code:

   ```sh
   podman exec ganbaru-server /usr/local/bin/ganbaru-server anchor setup --endpoint <address>:43823
   ```

4. [Add the server to your vault](#add-the-server-to-your-vault).

## Run it with Docker

1. Create the data folder. The container runs as user 65532, which must own the folder:

   ```sh
   sudo install -d -o 65532 -g 65532 -m 700 /srv/ganbaru-server
   ```

2. Start the server. It starts again after a reboot:

   ```sh
   sudo docker run -d --name ganbaru-server --restart unless-stopped \
     -p 43823:43823 -v /srv/ganbaru-server:/data \
     ghcr.io/opengrimoire/ganbaru-server:latest anchor
   ```

3. Print a setup code:

   ```sh
   sudo docker exec ganbaru-server /usr/local/bin/ganbaru-server anchor setup --endpoint <address>:43823
   ```

4. [Add the server to your vault](#add-the-server-to-your-vault).

On SELinux systems such as Fedora, add `:Z` to the end of the `-v` value.

A NAS container screen needs the same settings: the image, the `anchor` or `relay` command, port 43823, a folder at `/data` owned by user 65532, and a restart policy.

## Run the binary with systemd

1. Download the binary for your release with its checksums, and check them (use `linux_aarch64` on 64-bit ARM):

   ```sh
   base=https://github.com/opengrimoire/ganbaru/releases/download/app-v<version>
   curl -LO "$base/ganbaru-server_<version>_linux_x86_64" -LO "$base/SHA256SUMS"
   sha256sum --check --ignore-missing SHA256SUMS
   ```

2. Install the binary:

   ```sh
   sudo install -m 755 ganbaru-server_<version>_linux_x86_64 /usr/local/bin/ganbaru-server
   ```

3. Create a system user for the server:

   ```sh
   sudo useradd --system --home-dir /var/lib/ganbaru-server --shell /usr/sbin/nologin ganbaru-server
   ```

4. Create the service:

   ```sh
   sudo tee /etc/systemd/system/ganbaru-server.service >/dev/null <<'EOF'
   [Unit]
   Description=Ganbaru server
   After=network-online.target
   Wants=network-online.target

   [Service]
   User=ganbaru-server
   StateDirectory=ganbaru-server
   StateDirectoryMode=0700
   Environment=GANBARU_SERVER_DATA_DIR=/var/lib/ganbaru-server
   ExecStart=/usr/local/bin/ganbaru-server anchor
   Restart=on-failure
   OOMPolicy=continue
   NoNewPrivileges=true
   PrivateTmp=true
   ProtectHome=true
   ProtectSystem=strict

   [Install]
   WantedBy=multi-user.target
   EOF
   ```

5. Start the service:

   ```sh
   sudo systemctl daemon-reload
   sudo systemctl enable --now ganbaru-server
   ```

6. Print a setup code:

   ```sh
   sudo -u ganbaru-server GANBARU_SERVER_DATA_DIR=/var/lib/ganbaru-server ganbaru-server anchor setup --endpoint <address>:43823
   ```

7. [Add the server to your vault](#add-the-server-to-your-vault).

## Reach it from other places

**A mesh VPN (safest, recommended).** It connects your devices to each other.

- Put the server and every device on the same VPN. Use the server's VPN address as `<address>`. The Ganbaru port is not open to the Internet.
- Use [NetBird](https://netbird.io) (recommended) or [Tailscale](https://tailscale.com). They take about the same work to set up. NetBird is recommended because it is fully open source and you can host all of it.
- Turn off the sign-in expiration, or your devices disconnect until you sign in again. In NetBird, turn off Peer Session Expiration in Settings > Authentication (24 hours by default). In Tailscale, turn off key expiry for each device in the Machines page (180 days by default). After that, remove a lost device from the VPN account yourself.
- [Headscale](https://headscale.net) uses the Tailscale apps with your own server. That server needs a public address and a domain. Its devices stay signed in by default.
- Plain [WireGuard](https://www.wireguard.com) needs no account. You add each device by hand, and usually forward the WireGuard port on your router.
- Any other mesh VPN works, such as ZeroTier or NordVPN's Meshnet. A VPN that only hides where you browse from, such as Proton VPN, does not work for this.
- Phones need the VPN app on. They allow only one VPN at a time, so turn off any other VPN on the phone to sync away from home.
- To open the port only on the VPN and not on the home network, run this instead of the command above: `sudo ufw allow in on wt0 to any port 43823 proto tcp`. `wt0` is the NetBird interface. With Tailscale, use `tailscale0`.

**A forwarded port.**

- Forward TCP 43823 on your router to the server. A rented server needs no forwarding, but some VPS providers also have a firewall in their control panel.
- Use a domain name you control, or a dynamic DNS name if your home address changes.
- Traffic stays encrypted and pinned, and the server limits connections from unknown addresses ([details](../../data/security/network-and-privacy.md)).

A setup code holds up to four addresses. Give the local address first, because many routers cannot reach their own public address from inside: `--endpoint 192.168.1.20:43823 --endpoint <address>:43823`. The addresses are part of the code. To change them later, remove the server and add it again.

## Add the server to your vault

A setup code works for 10 minutes and for one vault. Print a new one when it expires.

1. On a desktop that is an admin of the vault, open Settings > Sync. A desktop that syncs with nothing yet can also add a server.
2. Choose **Add device**.
3. Switch the dialog title to **a server**.
4. Paste the code and choose **Add server**.
5. For an anchor, keep **Make this server the main device** checked. If the current anchor device is off, the desktop waits for it. Once it is on, enter the same code again, or a new one if it expired.

Every device then learns the server and dials it from any network.

An anchor server takes the anchor role only when you add it. If a desktop holds the anchor later, the server keeps serving but cannot take the anchor back. To give it the anchor, remove the server and add it again on an empty data folder.

You cannot regenerate the recovery kit while a server is the anchor. Take the anchor to a desktop first.

## Deliver to other people

An anchor can also deliver invitations and shared items between you and other people. This is off until you turn it on. A relay does this without any of these steps.

The server then starts a relay beside the anchor, as a separate process. That process has its own port, certificate, and storage in the `companion` folder of the data folder. The operating system keeps it away from the vault and its keys, and it can only accept connections and use its own folder. [Collaboration security](../../data/security/collaboration.md) owns the boundary.

It needs Linux 5.13 or later with Landlock turned on. Raspberry Pi OS, Unraid, and some NAS systems do not have it. There, the server refuses to start this process and keeps the full copy, and a separate relay can deliver instead.

1. Open TCP port 43824 for the way you installed the server. A server on a home network also needs this port forwarded on the router.

   With Podman, publish the port and restart the server:

   ```sh
   sed -i -e '/^PublishPort=43824:/d' -e 's/^PublishPort=43823:.*/&\nPublishPort=43824:43824/' ~/.config/containers/systemd/ganbaru-server.container
   systemctl --user daemon-reload
   systemctl --user restart ganbaru-server
   ```

   With Docker, create the container again with both ports. The data folder keeps your data:

   ```sh
   sudo docker stop ganbaru-server
   sudo docker rm ganbaru-server
   sudo docker run -d --name ganbaru-server --restart unless-stopped \
     -p 43823:43823 -p 43824:43824 -v /srv/ganbaru-server:/data \
     ghcr.io/opengrimoire/ganbaru-server:latest anchor
   ```

   With Podman or the binary, also allow the port in the firewall. The command does nothing on a machine without one:

   ```sh
   sudo sh -c 'if command -v ufw >/dev/null; then ufw allow 43824/tcp; fi; if command -v firewall-cmd >/dev/null; then firewall-cmd --permanent --add-port=43824/tcp && firewall-cmd --reload; fi'
   ```

2. On an admin desktop, open the **Invitation server** row in Settings > Contacts.
3. Choose **Use this vault's server**.
4. Enter the address that other people reach the server at, and choose **Set up**. A local or VPN address works only for people on that network.

The app checks that the address reaches your server. A home router can block this check from inside the network. The app then says that it could not check the address.

To turn it off, open the server in Settings > Sync. The server stops the process and closes its port, but it keeps the `companion` folder. When you turn it on again, existing shares work again.

- People who share with you learn this address, as with any relay.
- A shared space that already uses another server stays there.
- The shared spaces use the relay limits below. An anchor uses the default limits.
- The separation depends on the Linux kernel. A relay on another machine does not depend on it.

## Contact mailboxes

A relay can also hold person mailboxes. People who are never online together can then exchange contact requests, invitations, and acceptances. Mailboxes are on by default.

- Each mailbox needs its own setup code from `relay setup`. An admin of a vault that the relay holds through a setup code can create one without a code, by signing the mailbox owner key. It counts against the vault's `--max-claims` limit.
- Each mailbox holds at most 128 sealed messages that the relay cannot read, each for at most 9 days.
- A relay holds 1024 mailboxes unless `--max-mailboxes` sets another number. `--max-mailboxes 0` turns them off, existing ones included.
- An anchor holds no mailboxes itself. The relay beside it does, once you [turn it on](#deliver-to-other-people).

Each person needs a mailbox to send and receive invitations. A desktop creates one from the **Invitation server** row in Settings > Contacts. It uses the vault's own server when the desktop holds a vault admin key, or else a separate relay setup code.

## Shared spaces

An admin of a vault that was added with a setup code can add further spaces to the same relay without another code.

- An admin of the vault signs each claim, and so does an admin of the new space.
- A vault adds at most 64 spaces unless `--max-claims` sets another number. `--max-claims 0` turns this off and keeps the spaces already added.
- A space added this way cannot add other spaces.
- A desktop whose vault is on a relay, or on an anchor that delivers to other people, adds each shared space it anchors by itself. When the relay refuses or cannot be reached, the space stays direct and the desktop tries again later.

While the vault has added at least one space, the vault keeps half of the quota, and its spaces share the other half. Neither half trims the other, so space members cannot push out personal data.

- Over its half, the vault loses its own oldest data.
- Over their half, the spaces lose the oldest data of the largest space.
- Removing the last space gives the vault the whole quota again.
- Removing the vault keeps its spaces under the same half. The vault can then come back only with a setup code.

## Removed devices

When a removal changes the keys of a space and a device registers the new key on the relay, the relay stops serving content to devices that hold only the older keys.

- A device that was away and was not removed has 30 days to catch up, unless `--catch-up-days` sets another number (at most 365).
- `--catch-up-days 0` gives it no time, so it must reach another device directly.
- The relay measures the limit with the server's clock. Once the limit passes, a longer setting does not reopen it.

## Authorization records

A relay carries the sealed authorization records of each space, so members learn of enrollments and removals while the anchor is away.

- Only an admin key of the space adds records.
- Records count against the storage quota and stay until the space is removed or repaired.
- A space holds at most 16 MiB and 65,536 records. The anchor keeps at least half of that for the chain of entries in force.

## Proposals

A relay also holds the sealed proposals of a shared space until the anchor reads them. A member can then propose a change while no direct link reaches the anchor.

- Any member deposits proposals. An admin key of the space reads and drops them.
- Each admin key has a share of 64 proposals and 256 KiB. Past that share, its own oldest proposals go.
- Unsigned deposits count against their source address, with the same share. Together they have a limit of 256 proposals and 1 MiB. Past that limit, the relay refuses a deposit.
- One member with many addresses can fill the unsigned part for a time. That never takes from an admin key's share.
- Proposals do not count against the storage quota or the authorization records.
- The anchor refuses a proposal older than 8 days, and drops what it read.
- A new key epoch empties the proposals.

## Log heads

A device that joins a space asks the anchor for the current head of the space's authorization log, through a proposal. The anchor stores its signed and sealed answer on the relay, and any member fetches it.

- A space keeps 64 answers. Past that, the oldest go.
- A new key epoch, a wipe, or an epoch repair removes all answers. A device whose answer is gone asks again.

## Shared space checkpoints

A relay can also hand a shared space's sealed checkpoint to a person who joins the space. The relay cannot read the checkpoint.

- The relay gives it out once, to whoever presents the one-time secret from the invitation answer, then deletes it.
- Each checkpoint lasts at most a day. Once opened, it must be read within 15 minutes.
- A space holds at most 2 checkpoints. A relay holds 8 (1 GiB in total) unless `--max-checkpoints` sets another number. `--max-checkpoints 0` turns them off.
- The app uses a checkpoint only when the joiner cannot reach the space's anchor directly.

## Adding a device through the server

A new computer or phone can join through an anchor server without meeting another device, for example after you lose every device.

1. Run `anchor setup` on the server for a fresh code.
2. On a new computer, switch the first launch title to **a server**. Or choose **Add device** in Settings > Sync, switch the dialog title to **a server**, and choose to enter its setup code.
3. On the computer, paste the code. The server adds the computer as an admin, and the computer copies the vault.
4. On a phone, choose **Connect to a server** on the first launch or in Settings > Sync. Scan the QR code that `anchor setup` shows, or paste its code.
5. If the server refuses, for example because its admin key was removed, choose **Use the recovery kit instead** and enter the kit too.

- On a computer's first launch, a server that runs no vault yet receives this computer's vault instead, and becomes its anchor.
- On a phone, the copy replaces the vault on the phone. The app backs up anything already added there first.
- A phone cannot put its vault on an empty server yet. Add the server from a desktop first.
- A device that joins this way is an admin of the vault.
- If it is your only device besides the server, keep the recovery kit safe. You need it to recover if you lose the device.
- If the copy fails, repeat with a fresh code.

The code alone is enough, because printing it takes a shell on the server, which can already read the vault. The new device opens the copy only after the vault's log adds its own keys. Until an enrolled device shares the person key with it, the new device cannot sign contact cards or requests.

## Updates

The app updates itself. A server that falls behind stops working with the app once the sync format changes, so keep the server updating too:

- **Podman** with the file above checks `latest` every day. It returns to the previous image if the new one does not start. To update at once, run `podman auto-update`.
- **Docker:** Run `sudo docker pull ghcr.io/opengrimoire/ganbaru-server:latest`, then `sudo docker stop ganbaru-server`, `sudo docker rm ganbaru-server`, and the same `docker run`. Keep port 43824 if the server [delivers to other people](#deliver-to-other-people).
- **Binary:** Download, check, and install the new release with steps 1 and 2 of [Run the binary with systemd](#run-the-binary-with-systemd). Then run `sudo systemctl restart ganbaru-server`.

When the server needs an update, the app shows these steps with the commands filled in for your server.

To choose when you update, use `:<version>` or `@sha256:<digest>` (from the release job summary) in place of `:latest`.

- A failed upgrade leaves the data folder as it was.
- After a newer version has run, an older one cannot use the folder.
- Do not restore an old copy of an anchor's folder over one your devices used. The old copy signs with the same keys, and devices treat that as a fork.
- To recover from a bad release, update to the fixed one.
- When the server and a device run versions that cannot talk, Sync on the device says which one needs an update.

## Stopped commands

`relay remove-space` and `anchor backup` need a stopped server. Run them in a temporary container that shares the data folder:

- **Podman:**
  1. Run `systemctl --user stop ganbaru-server`.
  2. Run `podman run --rm -v ~/ganbaru-server:/data:Z --userns keep-id:uid=65532,gid=65532 ghcr.io/opengrimoire/ganbaru-server:latest <command>`.
  3. Start the server again with `systemctl --user start ganbaru-server`.
- **Docker:**
  1. Run `sudo docker stop ganbaru-server`.
  2. Run `sudo docker run --rm -v /srv/ganbaru-server:/data ghcr.io/opengrimoire/ganbaru-server:latest <command>`.
  3. Start the server again with `sudo docker start ganbaru-server`.
- **systemd:**
  1. Run `sudo systemctl stop ganbaru-server`.
  2. Run `sudo -u ganbaru-server GANBARU_SERVER_DATA_DIR=/var/lib/ganbaru-server ganbaru-server <command>`.
  3. Start the server again with `sudo systemctl start ganbaru-server`.

`relay setup`, `relay spaces`, and `relay revoke-setup` work while the server runs.

## Backups

An anchor's vault also lives on your devices. To make a file that restores on any new device with the recovery kit:

1. Run `anchor backup --out /data/vault.ganbaru-backup` as a [stopped command](#stopped-commands). With systemd, use `--out /var/lib/ganbaru-server/vault.ganbaru-backup`.
2. Copy the file off the server.
3. Delete the file on the server.

A copy of the data folder is not a backup for another machine. Copy the folder only to move the server, and never run both copies.

An activated anchor whose vault database is missing or empty refuses to sync or back up, and never starts an empty vault. Move the data folder aside, and set the server up again from an enrolled desktop.

A relay holds only copies of what your devices hold. If you lose its folder, run a fresh relay, remove the old one in Settings, and add the new one.

## Removing a server

1. On an admin desktop, take the anchor first if the server holds it.
2. Remove the server in Settings > Sync.
3. For an anchor, also remove it from the device list.
4. Stop the server.
5. Delete its data folder.

A relay deletes what it stores for the vault when the desktop can reach it.
