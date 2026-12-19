# Self-hosted server

**Status: Implemented in source.** The optional `ganbaru-server` program runs on a machine you control. Relay mode, anchor mode, and their Settings exist; physical acceptance is pending.

This is the setup guide. Every step is a command you can paste, so you can also give this page to an AI assistant. [Sync](../../data/sync.md) owns the behavior, and [Network and privacy](../../data/security/network-and-privacy.md) owns the security boundary.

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
- It holds the vault keys and can read the whole vault. Encryption does not protect the vault from that machine.

**Relay.** Use it on a rented server.

- It stores encrypted changes until your devices pick them up.
- It cannot read them. It sees only sizes, timing, and opaque ids.
- It keeps at most 2 GiB per vault, for 90 days (`--quota-mib`, `--max-age-days`).
- When a vault adds shared spaces, the vault keeps half of that quota, and the spaces share the other half ([Shared spaces](#shared-spaces)).

## What you need

- A Linux machine that stays on, x86_64 or 64-bit ARM. A relay fits the smallest rented server. An anchor needs disk space for the whole vault.
- TCP port 43823, reachable from your devices through a VPN or a forwarded port. You need no domain or certificate, because devices pin the server's certificate.
- No TLS-terminating proxy in front of the server. Plain TCP forwarding is fine.
- An open port in the machine's firewall, if it has one. Fedora and many servers turn one on. Run `sudo ufw allow 43823/tcp`, or `sudo firewall-cmd --permanent --add-port=43823/tcp && sudo firewall-cmd --reload`. Docker usually opens published ports by itself. `setup` prints the same reminder, and the app says so when it cannot reach the server.
- The same version as your app. Ganbaru updates itself, so let the server update too ([Updates](#updates)).

Below, `<address>` is an address your devices can reach. You can replace `anchor` with `relay`. `ganbaru-server help` lists every command.

## Run it with Podman

Podman 5 or later is recommended. It runs the server without root and updates it automatically.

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

**A VPN (safest, recommended).**

- Put the server and every device on the same VPN. Use the server's VPN address as `<address>`. No port is open to the Internet.
- [Tailscale](https://tailscale.com) is the easiest. [Headscale](https://headscale.net) (a self-hosted Tailscale server) and [NetBird](https://netbird.io) are fully open and self-hostable. Plain [WireGuard](https://www.wireguard.com) works too. All are fast.
- Phones need the VPN app on.
- If the server has a firewall, allow the port on the VPN, for example `sudo ufw allow in on tailscale0 to any port 43823 proto tcp`.

**A forwarded port.**

- Forward TCP 43823 on your router to the server. On a rented server, open the port, for example with `sudo ufw allow 43823/tcp`.
- Use a domain name you control, or a dynamic DNS name if your home address changes.
- Traffic stays encrypted and pinned, and the server limits connections from unknown addresses ([details](../../data/security/network-and-privacy.md)).

A setup code holds up to four addresses. Give the local address first, because many routers cannot reach their own public address from inside: `--endpoint 192.168.1.20:43823 --endpoint <address>:43823`. The addresses are part of the code. To change them later, remove the server and add it again.

## Add the server to your vault

A setup code works for 10 minutes and for one vault. Print a new one when it expires.

1. On a desktop that is an admin of the vault, open Settings > Sync. A desktop that syncs with nothing yet can also add a server.
2. Choose **Add device**.
3. Switch the dialog title to **a server**.
4. Paste the code.
5. For an anchor, keep **Make this server the anchor** checked. If the current anchor device is off, the desktop waits for it. Once it is on, enter the same code again, or a new one if it expired.

Every device then learns the server and dials it from any network.

An anchor server takes the anchor role only when you add it. If a desktop later takes the anchor, or you kept the anchor on a desktop, the server keeps serving but cannot take the anchor back. To give it the anchor, remove the server and add it again on an empty data folder.

You cannot regenerate the recovery kit while a server is the anchor. Take the anchor to a desktop first.

## Contact mailboxes

A relay can also hold person mailboxes. People who are never online together can then exchange contact requests, invitations, and acceptances. Mailboxes are on by default.

- Each mailbox needs its own setup code from `relay setup`.
- The exception: an admin of a space that the relay holds through a setup code can create a mailbox without a code. That admin signs the mailbox owner key, and the owner signs the creation. The mailbox counts against the same `--max-claims` limit as the spaces that vault added.
- Each mailbox holds at most 128 sealed messages that the relay cannot read. It keeps each message for at most 9 days.
- A relay holds 1024 mailboxes unless `--max-mailboxes` sets another number. `--max-mailboxes 0` turns them off, existing ones included.
- A mailbox needs a relay. An anchor holds no mailboxes.

To send and receive invitations, each person needs a mailbox. A desktop creates one under Settings > Contacts > Invitations:

- On the vault's own relay, when the vault uses one and the desktop holds a vault admin key.
- Elsewhere, from a relay setup code that differs from the vault's own server code.

## Shared spaces

An admin of a vault that was added with a setup code can add further spaces to the same relay without another code.

- An admin of the vault signs each claim, and so does an admin of the new space.
- A vault adds at most 64 spaces unless `--max-claims` sets another number. `--max-claims 0` turns this off and keeps the spaces already added.
- A space added this way cannot add other spaces.
- A desktop whose vault is on a relay adds each shared space it anchors by itself. It does this when it founds the space, and also for spaces founded earlier. When the relay refuses or cannot be reached, the space stays direct and the desktop tries again later.

The vault and the spaces it added share one storage quota, split by a fixed line:

- While the vault has added at least one space, the vault may hold half of the quota. The spaces it added share the other half.
- Neither side trims the other. Every member of a shared space can fill it and must not push out personal data, and a full vault must still leave room for shared spaces.
- Over its half, the vault loses its own oldest data.
- Over their half, the added spaces lose the oldest data of whichever space holds the most.
- Adding the first space lowers the vault's limit. The relay trims the vault to the new limit on the vault's next write or within 10 minutes.
- Removing the last space gives the vault the whole quota again.
- Removing a space frees its place.
- Removing the vault keeps the spaces it added, still under the same shared half. A removed vault whose spaces remain can be added again only with a setup code.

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
- A deposit that no admin key signed counts against its source address, with the same share. All unsigned deposits together have a limit of 256 proposals and 1 MiB. Past that limit, the relay refuses a deposit.
- Every member shares the credential, so the relay cannot tell apart members behind one address. One member with many addresses can fill the unsigned part for a time. That takes nothing from an admin key's share, the authorization records, or the storage quota.
- Proposal bytes do not count in the space's stored bytes. The shares bound them instead.
- The relay expires no proposal by age, because it cannot read the signed time. The anchor refuses a proposal older than 8 days.
- The anchor drops what it read, whether or not it accepted it.
- A new key epoch empties the proposals.

## Log heads

A device that joins a space asks the anchor for the current head of the space's authorization log. It asks through the proposals above.

- The anchor signs the answer, seals it, and stores it on the relay with an admin key.
- Any member fetches the answer by an opaque id.
- A space keeps 64 answers. Past that, the oldest go.
- A new key epoch, a wipe, or an epoch repair removes all answers.
- A device whose answer is gone asks again.

## Shared space checkpoints

A relay can also hand a shared space's sealed checkpoint to a person who joins the space. The relay cannot read the checkpoint.

- A device of the space uploads the checkpoint.
- The relay gives it out once, to whoever presents the one-time secret from the invitation answer, then deletes it.
- Each checkpoint lasts at most a day. Once opened, it must be read within 15 minutes.
- A space holds at most 2 checkpoints. A relay holds 8 (1 GiB in total) unless `--max-checkpoints` sets another number. `--max-checkpoints 0` turns them off.
- Opening a checkpoint spends its secret. A second read gets the same refusal as a wrong secret.
- A relay at its connection limit refuses before it spends a secret.
- The app fetches through a grant only when the joiner cannot reach the space's anchor directly, and only from a space that names a relay.

## Adding a device through the server

A new computer or phone can join through an anchor server without meeting another device. Examples are a work PC, or a device that replaces every lost device.

1. Run `anchor setup` on the server for a fresh code.
2. On a new computer, switch the first launch title to **a server**. Or choose **Add device** in Settings > Sync, switch the dialog title to **a server**, and choose to enter its setup code.
3. On the computer, paste the code. The server adds the computer as an admin, and the computer copies the vault.
4. On a phone, choose **Connect to a server** on the first launch or in Settings > Sync. Scan the QR code that `anchor setup` shows, or paste its code.
5. If the server refuses, for example because its admin key was removed, choose **Use the recovery kit instead** and enter the kit too.

- On a computer's first launch, a server that runs no vault yet receives this computer's vault instead, and becomes its anchor.
- On a phone, the copy replaces the vault on the phone. The app backs up anything already added there first.
- A phone cannot put its vault on an empty server yet. Add the server from a desktop first.
- A device that joins this way is an admin of the vault.
- If it is your only device besides the server, keep the recovery kit safe. You need the kit to recover through the server if you lose the device.
- If the copy fails, repeat with a fresh code.

The code alone is enough, because printing it takes a shell on the server, which can already read the vault. The new device opens the copy only when the vault's log adds this device's own keys. Until an enrolled device shares the person key with it, the new device cannot sign contact cards or requests.

## Updates

The app updates itself. A server that falls behind stops working with the app once the sync format changes, so keep the server updating too:

- **Podman** with the file above checks `latest` every day. It returns to the previous image if the new one does not start. To update at once, run `podman auto-update`.
- **Docker:** Run `sudo docker pull ghcr.io/opengrimoire/ganbaru-server:latest`, then `sudo docker stop ganbaru-server`, `sudo docker rm ganbaru-server`, and the same `docker run`.
- **Binary:** Download, check, and install the new release with steps 1 and 2 of [Run the binary with systemd](#run-the-binary-with-systemd). Then run `sudo systemctl restart ganbaru-server`.

When the server needs an update, the app shows these steps with the commands filled in for your server.

To choose when you update, use `:<version>` or `@sha256:<digest>` (from the release job summary) in place of `:latest`.

- Each start upgrades the data folder in one transaction per step, so a failed upgrade leaves the folder as it was.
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
  2. Run `sudo docker run --rm -v /srv/ganbaru-server:/data ghcr.io/opengrimoire/ganbaru-server:latest <command>`. On SELinux systems, add `:Z` to the end of the `-v` value.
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

An activated anchor whose vault database is missing or empty refuses to sync or back up. It does not start an empty vault. Move the data folder aside, and set the server up again from an enrolled desktop.

A relay holds only copies of what your devices hold. If you lose its folder, run a fresh relay, remove the old one in Settings, and add the new one.

## Removing a server

1. On an admin desktop, take the anchor first if the server holds it.
2. Remove the server in Settings > Sync.
3. For an anchor, also remove it from the device list.
4. Stop the server.
5. Delete its data folder.

A relay deletes what it stores for the vault when the desktop can reach it.
