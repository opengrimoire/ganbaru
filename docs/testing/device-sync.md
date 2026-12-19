# Device sync acceptance

**Status: Partial.** Automated pairing, snapshot bootstrap, transport, and replication tests pass. Physical desktop and Android acceptance is pending. Record the result below when a maintainer completes it. [Sync](../data/sync.md) specifies enrollment and snapshot bootstrap.

## Required setup

- Two supported Linux or Windows desktops: A coordinates, and B is enrolled.
- A third desktop C with its own vault, for the first-copy pass.
- One Android 10 or newer phone (P). All devices are on the same private LAN.
- Release builds from the same revision, and a fresh Android installation for the first pass.
- A development build on A, for the vault lock case.
- A desktop vault that contains one identifiable item of each kind:
  - A Calendar event with an alarm and Pomodoro configuration.
  - A Project task and a managed project file.
  - A Note and an attachment.
  - A Chat channel, a Quick note, and a custom theme.
  - A distraction usage limit and history.
  - A Music item and a playlist.
  - A profile or project asset.
- One music file and one project folder outside the vault.

## Acceptance script

1. **Pairing onboarding.** Choose a desktop vault.
   - The add-device screen opens before the welcome tour. It shows a QR code and a renewal countdown, and the code renews automatically.
   - Skip the screen. The app moves on to the welcome tour and completes add-device onboarding. The add-device screen does not return after restart.
   - Back shows disabled on the add-device screen and on the first tour screen.
   - On Android, the camera preview stays dark with a `Use camera` button until you tap it. Only then does the system ask for the camera permission. Once allowed, later scanners start at once.
   - Scan from a normal handheld distance. The camera stops, the success state names the desktop, and Continue offers the first copy of the synced vault.
   - An untouched starter vault shows no replacement warning.
   - Data settings and the top-bar control reopen the same scanner.
2. **First copy with local data.** On a clean run, skip adding the phone. Add Android-only data, then add the phone from Settings > Sync.
   - Before the phone joins, a warning explains that the data cannot be merged and that Settings > Sync keeps a backup.
   - Cancel starts nothing.
   - Confirm. The phone joins and copies the synced vault from the coordinator. Every prepared record and asset opens on Android, and Settings > Sync lists the backup.
   - Choose Restore on that row. It asks for confirmation. While the phone is enrolled, it refuses with a leave sync message, and the synced vault stays in use. After you leave sync, it restores.
   - Export the backup to Downloads. A copy of the archive is saved.
   - With storage too full for the backup, the enrollment is refused with a storage message. The Android data stays in use.
   - A third replaced vault drops the oldest backup.
   - External music and project bytes are not copied.
   - `Delete` removes the backup.
3. **Offline editing.** Restart both apps. Make the desktop unreachable and edit on Android.
   - Scheduled Calendar alarms and anti-distraction enforcement continue.
   - Edit on the disconnected desktop too, and record distraction usage there.
4. **Reconnect.** Reconnect both devices. Take no other action.
   - Each edit reaches the other device.
   - Both show the combined distraction usage total exactly once.
   - A Calendar alarm change made on desktop reaches Android's native schedule after the next exchange.
5. **Every device writes.** Edit Calendar, Notes, Projects, Chat organization, Music, and Quick notes on B and P at once. Edit the same records again while they are disconnected, then reconnect.
   - Every edit converges on all devices or shows its conflict choice.
   - Restart preserves the result.
   - No device ever prompts or refuses an edit because another device is enrolled.
6. **Interrupted copies.** Interrupt connectivity with airplane mode on P during a first copy. In a separate pass, interrupt a fresh copy.
   - The download resumes from the last offset.
   - Nothing replaces the vault in use before the copy is complete and validated.
   - A first copy comes only from the coordinator.
   - A fresh copy requested while the coordinator is busy waits up to 90 seconds. A live member desktop then serves it.
7. **Removal and recovery.** Remove B on A.
   - B's later edits never reach A or P, and B stops counting for stability.
   - A removed offline device learns on its next request that it was removed. It stops exchanging and keeps its copy writable.
   - When the coordinator itself was removed, use the separately confirmed recovery action. It removes this device from every peer and keeps its copy as a standalone writable vault. Nothing merges.
8. **Version mismatch.** Use builds with different embedded migration sets or LAN sync protocol versions.
   - They cannot pair.
   - An enrolled device on an older version is refused at hello with the update message. The refusal comes before any exchange, snapshot, or replacement.
   - Nothing is held or lost. Updating every device restores sync.
9. **Desktop with local data.** Add C, which holds an independent vault. C offers a folder for the synced vault:
   - The default platform folder when it is empty.
   - Otherwise an empty sibling folder named after the vault.
   - Or a chosen empty folder. A folder with files, or a folder inside another vault, is refused.
   - `Copy vault to this device` shows the replacement warning. Confirm: C downloads the snapshot and opens the synced vault read-write in that folder. The old vault stays untouched and listed in the vault picker.
   - Add a desktop that already holds the same vault. The app replaces it with carry-forward and a rollback copy.
10. **Interrupted activation.** Kill the app during snapshot activation on C. On P, edit the starter and skip onboarding, then kill the app during snapshot activation. Restart each.
    - Staging recovery opens either the old state or the new vault, never a mix.
    - The edited starter was backed up before the swap.
    - Only superseded, backed-up folders are removed.
11. **Vault lock.** Open A's vault folder from a production build, then from a development build.
    - The second build refuses with the message that the folder is open in another Ganbaru app.
    - On a FUSE or SMB mount, the vault opens with the warning that the drive cannot tell whether another app has it open.
    - On Windows, a snapshot replacement keeps the vault locked after the swap.
12. **Acknowledgements and dormancy.** Leave B idle while P edits continuously. Move B's clock forward two weeks.
    - B never needs a fresh copy.
    - A's Data settings show B's last acknowledgement.
    - Turn P off, move A's clock forward 91 days, and run a pass. A shows P as dormant, and compaction advances past it.
13. **Fresh copy.** After the dormancy run, edit on P offline, then reconnect P.
    - P's edits reach A and B.
    - Sync status on P says it needs a fresh copy and offers one action. Nothing starts by itself.
    - Confirm. P pushes its own changes first, then copies the vault. P has every change, and its offline edits are kept.
14. **Asset collection.** Delete a Quick note image and empty the trash on A.
    - After the grace period and the next daily sweep, the image file is gone on every device.
    - An image that a conflict version still references is kept.

## Selection and restore cases

- Switch desktop vaults, including while an idle or break overlay is visible. No old overlay, tray action, or delayed playback callback can control the new vault.
- A failed drain of native delivery keeps the active folder and reports the failure. A concurrent folder action reports busy.
- A blocked Music source during vault selection keeps the track as an interruption. It never plays from an old load.
- On Android, cancel the backup picker. The active vault stays. A restore revokes old playback and notification surfaces before the replacement.
- The app rejects a corrupt or incomplete archive before the active vault changes. A later valid restore proceeds.

## Connectivity cases

Use a Linux coordinator behind UFW or firewalld, an enrolled Windows desktop, and an enrolled phone. For the overlay case, the coordinator and the phone also run Tailscale.

- Give the coordinator a new DHCP address in the same subnet. Enrolled devices reconnect within one retry interval through the reported endpoints. No new firewall prompt appears.
- Move the coordinator to another subnet while the phone is closed. The phone's remembered endpoints fail. Discovery finds the coordinator within about 5 seconds, and status shows the new address.
- Put the coordinator on Wi-Fi and Ethernet at once. It reports both addresses. Enrolled devices keep using the last one that answered.
- Put devices on different networks that share a Tailscale network. They sync over `100.x` addresses, and status says overlay network.
- A fresh firewall grant asks for the administrator password once. It covers TCP and UDP on IPv4 and IPv6. The phone connects over unique local IPv6 where the network offers it.
- Let another device take the coordinator's old address. The stale endpoint fails the pinned handshake, and the dial moves on. No error shows.
- Browse `_ganbaru._tcp` from a non-member device over two hours. It sees two unrelated instance names and two unrelated host names.
- Windows Defender's program rule admits both listener sockets and DNS-SD. The responder shares UDP 5353 with Avahi and the Windows mDNS service.
- Remove the installed package. It removes every TCP and UDP rule the app added, on IPv4 and IPv6.

## Automated durability coverage

Snapshot activation tests cover these cases:

- Staged bundle validation and replacement copies.
- The Android starter and replaced-vault backup decisions.
- Directory sync of the replaced folder and its parent before the old folder is deleted.

Quiescence tests cover concurrent operation rejection, fence release before reactivation, cancellation cleanup, and stalled-writer timeouts. These are filesystem-boundary tests. They do not prove power-loss durability on every platform.

## Maintainer record

| Field | Result |
| --- | --- |
| Revision | Not yet recorded |
| Desktop OS and version | Not yet recorded |
| Android device, OS, and WebView | Not yet recorded |
| Result | Pending physical run |
| Exceptions | None recorded |

Do not mark this passed from an emulator-only or source-only run.
