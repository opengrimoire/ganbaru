# Self-hosted server

**Status: Implemented in source.** The optional `ganbaru-server` program runs on a machine you control. Relay mode, anchor mode, and their Settings exist; physical acceptance is pending.

This is the setup guide. Every step is a command you can paste, so you can also hand this page to an AI assistant. [Sync](../../data/sync.md) owns the behavior and [Network and privacy](../../data/security/network-and-privacy.md) owns the security boundary.

## Do you need a server?

| Your devices | What to do |
| --- | --- |
| On the same network | Nothing. Enrolled devices find each other. |
| In different places, and a computer of the vault is usually on | Put every device on the same VPN (see [Reach it from other places](#reach-it-from-other-places)). Ganbaru reaches VPN addresses like local ones, with no server. |
| Rarely online at the same time, or no computer stays on | Run a server. It also lets a new computer join the vault with only a code. |

## Anchor or relay

Pick one mode per server, and one server per vault.

- **Anchor** (recommended on hardware you own, such as a home server, NAS, or old PC): a full, always-on copy of the vault. It keeps every device syncing while your computers are off, takes the anchor role, and lets a new computer or phone [join through it](#adding-a-device-through-the-server). It holds the vault keys and can read the whole vault, so encryption does not protect the vault from that machine.
- **Relay** (for a rented server): stores encrypted changes until your devices pick them up. It cannot read them; it sees only sizes, timing, and opaque ids. It keeps at most 2 GiB per vault for 90 days; a vault that adds shared spaces keeps half of that, and they share the other half (`--quota-mib`, `--max-age-days`).

## What you need

- A Linux machine that stays on, x86_64 or 64-bit ARM. A relay fits the smallest rented server; an anchor needs disk for the whole vault.
- TCP port 43823 reachable from your devices, through a VPN or a forwarded port. No domain or certificate is needed: devices pin the server's certificate. Do not put a TLS-terminating proxy in front of it; plain TCP forwarding is fine.
- If the machine has a firewall (Fedora and many servers turn one on), allow the port: `sudo ufw allow 43823/tcp`, or `sudo firewall-cmd --permanent --add-port=43823/tcp && sudo firewall-cmd --reload`. Docker usually opens published ports by itself. `setup` prints the same reminder, and the app says so when it cannot reach the server.
- The same version as your app. Ganbaru updates itself, so let the server update too ([Updates](#updates)).

Below, `<address>` is an address your devices can reach, and `anchor` can be replaced by `relay`. `ganbaru-server help` lists every command.

## Run it with Podman

Podman 5 or later is recommended: it runs the server without root and updates it automatically.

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

2. Start it, keep it running after you log out, and turn on daily updates:

   ```sh
   systemctl --user daemon-reload
   systemctl --user start ganbaru-server
   sudo loginctl enable-linger "$USER"
   systemctl --user enable --now podman-auto-update.timer
   ```

3. Print a setup code, then [add the server to your vault](#add-the-server-to-your-vault):

   ```sh
   podman exec ganbaru-server /usr/local/bin/ganbaru-server anchor setup --endpoint <address>:43823
   ```

## Run it with Docker

1. Create the data folder. The container runs as user 65532, which must own it:

   ```sh
   sudo install -d -o 65532 -g 65532 -m 700 /srv/ganbaru-server
   ```

2. Start the server. It comes back after a reboot:

   ```sh
   sudo docker run -d --name ganbaru-server --restart unless-stopped \
     -p 43823:43823 -v /srv/ganbaru-server:/data \
     ghcr.io/opengrimoire/ganbaru-server:latest anchor
   ```

3. Print a setup code, then [add the server to your vault](#add-the-server-to-your-vault):

   ```sh
   sudo docker exec ganbaru-server /usr/local/bin/ganbaru-server anchor setup --endpoint <address>:43823
   ```

On SELinux systems such as Fedora, add `:Z` to the end of the `-v` value. A NAS container screen needs the same settings: the image, the `anchor` or `relay` command, port 43823, a folder at `/data` owned by user 65532, and a restart policy.

## Run the binary with systemd

Download the binary for your release with its checksums (use `linux_aarch64` on 64-bit ARM), then create a user and a service:

```sh
base=https://github.com/opengrimoire/ganbaru/releases/download/app-v<version>
curl -LO "$base/ganbaru-server_<version>_linux_x86_64" -LO "$base/SHA256SUMS"
sha256sum --check --ignore-missing SHA256SUMS
sudo install -m 755 ganbaru-server_<version>_linux_x86_64 /usr/local/bin/ganbaru-server
sudo useradd --system --home-dir /var/lib/ganbaru-server --shell /usr/sbin/nologin ganbaru-server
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
sudo systemctl daemon-reload
sudo systemctl enable --now ganbaru-server
sudo -u ganbaru-server GANBARU_SERVER_DATA_DIR=/var/lib/ganbaru-server ganbaru-server anchor setup --endpoint <address>:43823
```

## Reach it from other places

- **A VPN (safest, recommended).** Put the server and every device on the same VPN, and use the server's VPN address as `<address>`. No port is open to the Internet. [Tailscale](https://tailscale.com) is the easiest. [Headscale](https://headscale.net) (a self-hosted Tailscale server) and [NetBird](https://netbird.io) are fully open and self-hostable, and plain [WireGuard](https://www.wireguard.com) works too. All are fast. Phones need the VPN app on. If the server has a firewall, allow the port on the VPN, for example `sudo ufw allow in on tailscale0 to any port 43823 proto tcp`.
- **A forwarded port.** Forward TCP 43823 on your router to the server, or open it on a rented server, for example with `sudo ufw allow 43823/tcp`. Use a domain name you control, or a dynamic DNS name if your home address changes. Traffic stays encrypted and pinned, and the server limits connections from unknown addresses ([details](../../data/security/network-and-privacy.md)).

A setup code holds up to four addresses. Give the local one first, because many routers cannot reach their own public address from inside: `--endpoint 192.168.1.20:43823 --endpoint <address>:43823`. The addresses are part of the code, so changing them later means removing the server and adding it again.

## Add the server to your vault

A setup code works for 10 minutes and one vault. Print a new one when it expires.

1. On a desktop that is an admin of the vault, open Settings > Data & Sync, choose **Add device**, switch the dialog title to **a server**, and paste the code. A desktop that syncs with nothing yet can add one too.
2. For an anchor, keep **Make this server the anchor** checked. If the current anchor device is off, the desktop waits for it; once it is on, enter the same code again, or a new one if it expired.

Every device then learns the server and dials it from any network.

An anchor takes the anchor role only when it is added. If a desktop later takes the anchor, or you kept it on a desktop, the server keeps serving but cannot take it back: remove the server and add it again on an empty data folder. The recovery kit also cannot be regenerated while a server is the anchor; take the anchor to a desktop first.

## Contact mailboxes

A relay can also hold person mailboxes, so people who are never online together can exchange contact requests, invitations, and acceptances. They are on by default. Each mailbox needs its own setup code from `relay setup`, unless an admin of a space the relay holds through a setup code creates it: that admin signs the mailbox owner key and the owner signs the creation, and the mailbox counts against the same `--max-claims` limit as the spaces that vault added. Each mailbox holds at most 128 sealed messages it cannot read, and keeps each one at most 9 days. A relay holds 1024 mailboxes unless `--max-mailboxes` says otherwise, and `--max-mailboxes 0` turns them off, existing ones included. A mailbox needs a relay; an anchor holds none. Sending and receiving invitations needs a mailbox for each person, and a desktop creates one under Settings > Contacts > Invitations, on the vault's own relay when the vault uses one and the desktop holds a vault admin key, or elsewhere from a relay setup code that differs from the vault's own server code.

## Shared spaces

An admin of a vault added with a setup code can add further spaces to the same relay without another code. Their admin signs each claim, and so does the admin of the new space. A vault adds at most 64 spaces unless `--max-claims` says otherwise, and `--max-claims 0` turns this off and keeps the spaces already added. The vault and the spaces it added share one storage quota, split by a fixed line: while the vault has added at least one space, it may hold half of the quota and the spaces it added share the other half. Neither side trims the other, because every member of a shared space can fill it and must not push out personal data, while a full vault must still leave shared spaces room. Over its half, the vault loses its own oldest data, and the added spaces lose the oldest data of whichever holds the most. Adding the first space lowers the vault's limit, and the relay trims the vault to it on the vault's next write or within 10 minutes; removing the last one gives the vault the whole quota again. Removing a space frees its place; removing the vault keeps the spaces it added, still under the same shared half. A removed vault whose spaces remain can be added again only with a setup code. A space added this way cannot add others. A desktop whose vault is on a relay adds each shared space it anchors by itself, at founding and for spaces founded earlier; when the relay refuses or cannot be reached, the space stays direct and the desktop tries again later.

## Removed devices

When a removal changes the keys of a space and a device registers the new key here, the relay stops serving content to devices that hold only the older keys. A device that was away and was not removed has 30 days to catch up, unless `--catch-up-days` says otherwise (at most 365); `--catch-up-days 0` gives it none, so it must reach another device directly. The limit is measured with the server's clock and, once passed, a longer setting does not reopen it.

## Authorization records

A relay carries the authorization records of each space, sealed, so members learn of enrollments and removals while the anchor is away. Only an admin key of the space adds to them. They count against the storage quota and stay until the space is removed or repaired, at most 16 MiB and 65,536 records per space; the anchor keeps at least half of that for the chain of entries in force.

## Proposals

A relay also holds proposals of a shared space, sealed, until the anchor reads them, so a member can propose a change while no direct link reaches the anchor. Any member deposits, and an admin key of the space reads and drops. Each admin key has a share of 64 proposals and 256 KiB, past which its own oldest go. A deposit that no admin key signed counts against its source address, with the same share, and against 256 proposals and 1 MiB for all of them, past which it is refused. Every member shares the credential, so the relay cannot tell apart members behind one address, and one member with many addresses can fill the unsigned part for a time; that takes nothing from an admin key's share, the authorization records, or the storage quota. Bytes of the lane are not counted in the space's stored bytes; its shares bound them instead. The relay expires no proposal by age, since it cannot read the signed time: the anchor refuses one older than 8 days, and drops what it read whether or not it accepted it, and a new key epoch empties the lane.

## Log heads

A device that joins a space asks the anchor, through the proposals above, for the current head of the space's authorization log. The anchor signs the answer, seals it, and stores it on the relay with an admin key; any member fetches it by an opaque id. A space keeps 64 answers, past which the oldest go, and a new key epoch, a wipe, or an epoch repair removes them all. A device whose answer is gone asks again.

## Shared space checkpoints

A relay can also hand a shared space's sealed checkpoint to a person joining it. A device of the space uploads it, and the relay gives it out once to whoever presents the one-time secret from the invitation answer, then deletes it; it cannot read it. Each checkpoint lasts at most a day, and once opened it must be read within 15 minutes; a space holds at most 2, and a relay holds 8 (1 GiB in total) unless `--max-checkpoints` says otherwise. `--max-checkpoints 0` turns them off. Opening a checkpoint spends its secret, so a second read gets the same refusal as a wrong secret, and a relay at its connection limit refuses before it spends one. The app fetches through a grant only when the joiner cannot reach the space's anchor directly, and only from a space that names a relay.

## Adding a device through the server

A new computer or phone, such as a work PC or one replacing every lost device, can join through an anchor server without meeting another device.

1. Run `anchor setup` on the server for a fresh code.
2. On the new computer, switch the first launch title to **a server**, or choose **Add device** in Settings > Data & Sync, switch the dialog title to **a server**, and choose to enter its setup code. Paste the code. The server adds the computer as an admin and it copies the vault. On the first launch, a server that runs no vault yet receives this computer's vault instead and becomes its anchor.
3. On a phone, choose **Connect to a server** on the first launch or in Settings > Data & Sync, then scan the QR code `anchor setup` shows or paste its code. The copy replaces the vault on the phone, and anything already added there is backed up first. A phone cannot put its vault on an empty server yet; add the server from a desktop first.
4. If the server refuses, for example because its admin key was removed, choose **Use the recovery kit instead** and enter the kit too.

A device that joins this way is an admin of the vault. If it is your only device besides the server, keep the recovery kit safe: it is how you recover through the server if you lose the device.

The code alone is enough because printing it takes a shell on the server, which can already read the vault. The new device opens the copy only when the vault's log adds this device's own keys. Until an enrolled device shares the person key with it, it cannot sign contact cards or requests. If the copy fails, repeat with a fresh code.

## Updates

The app updates itself, and a server that falls behind stops working with it once the sync format changes, so keep the server updating too:

- **Podman** with the file above checks `latest` every day, and returns to the previous image if the new one does not start. To update at once, run `podman auto-update`.
- **Docker:** `sudo docker pull ghcr.io/opengrimoire/ganbaru-server:latest`, then `sudo docker stop ganbaru-server`, `sudo docker rm ganbaru-server`, and the same `docker run`.
- **Binary:** download, check, and install the new release with the first four commands of [Run the binary with systemd](#run-the-binary-with-systemd), then `sudo systemctl restart ganbaru-server`.

When the server needs an update, the app shows these steps with the commands filled in for your server.

To choose when you update, use `:<version>` or `@sha256:<digest>` (from the release job summary) in place of `:latest`.

Each start upgrades the data folder in one transaction per step, so a failed upgrade leaves it as it was. After a newer version has run, an older one cannot use the folder. Do not restore an old copy of an anchor's folder over one your devices used: it signs with the same keys, and devices treat that as a fork. To recover from a bad release, update to the fixed one. When the server and a device run versions that cannot talk, Sync on the device says which one needs an update.

## Stopped commands

`relay remove-space` and `anchor backup` need a stopped server. Run them in a temporary container that shares the folder (Podman: `systemctl --user stop ganbaru-server`, then `podman run --rm -v ~/ganbaru-server:/data:Z --userns keep-id:uid=65532,gid=65532 ghcr.io/opengrimoire/ganbaru-server:latest <command>`, then start it again; Docker: the same with `sudo docker` and `/srv/ganbaru-server`; systemd: stop the service and run the command as `ganbaru-server` with `GANBARU_SERVER_DATA_DIR` set). `relay setup`, `relay spaces`, and `relay revoke-setup` work while it runs.

## Backups

An anchor's vault also lives on your devices. For a file that restores on any new device with the recovery kit, run `anchor backup --out /data/vault.ganbaru-backup` as a stopped command, copy the file off the server, and delete it there. A copy of the data folder is not a backup for another machine; copy it only to move the server, and never run both copies. An activated anchor whose vault database is missing or empty refuses to sync or back up instead of starting an empty vault; move the data folder aside and set the server up again from an enrolled desktop.

A relay holds only copies of what your devices hold. Without its folder, run a fresh relay, remove the old one in Settings, and add the new one.

## Removing a server

On an admin desktop, take the anchor first if the server holds it. Remove the server in Settings > Data & Sync, and remove an anchor from the device list too. Then stop the server and delete its data folder. A relay deletes what it stores for the vault when the desktop can reach it.
