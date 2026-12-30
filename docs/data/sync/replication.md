# Concurrent replication

**Status: Implemented.** This document defines what replicates between the devices of a vault and how local writes become signed operations. It also covers conflicts, recovery, sync controls, bootstrap, managed assets, encrypted backups, and asset collection.

Back to the overview: [Sync](../sync.md).

Related documents:

- [Sync merge rules](../../algorithms/sync/README.md) owns merge semantics and worked examples.
- [Sync schema](../schema/sync.md) owns the engine tables, the conformance rules, and the list of replicated tables.
- [Network and privacy](../security/network-and-privacy.md) owns the network surface and key storage.
- Feature documents own user-facing behavior: [Quick notes](../../features/quick-notes.md), [Themes](../../features/themes/README.md), [Contacts and invitations](../../features/collaboration/README.md), [Music](../../features/music/README.md), and [Calendar](../../features/calendar/README.md).

Replicated content:

- Quick notes and their tags, portable preferences, user themes, and contacts.
- The Music library, and Projects with working folder bindings.
- Calendar, and Focus history with device activity.
- Distraction rules, daily usage totals, and block history.
- Chat organizational content.
- The Notes structure, databases, comments, suggestions, and assets.

The engine divides a vault into spaces:

- Each replicated row has one home space.
- A seal publishes only rows of the space it seals. A replica applies an operation only to rows of its space.
- An anchor-sequenced bind moves the rows under a project, a Notes folder or page, or a Chat channel into a shared space. The log of that space restates the moved rows as baseline operations, so members without the parent log receive them.
- A fresh root is a channel or conversation that binds into its child space before any of its rows seal into the parent. See [fresh roots](../../algorithms/sync/spaces.md#fresh-roots).

The share command founds a shared space for each scope kind a release shares. [Spaces and binds](../../algorithms/sync/spaces.md) owns the rules and their known gaps. [Collaboration space decisions](../../architecture/decisions/collaboration-spaces.md) gives the reasons.

## Table classes and domains

General rules:

- Every table has an explicit class in the engine manifest: replicated, owned children, derived, local, or engine. A test fails on any unclassified table or column, and an unknown table never replicates.
- The manifest is a registry of sync domains. Each domain declares its tables and the policy of every trigger on them.
- Replicated tables travel as operations and are writable on every device.
- Local tables and local columns hold device state and never travel. Snapshot copies empty or reset them. A replacement restores them from the live database of the receiver.
- Domains may register [materialize hooks](../../algorithms/sync/README.md#materialize-hooks) that keep hook columns and derived tables current after remote changes.
- A domain mints fresh random ids for [owned rows](../../algorithms/sync/README.md#owned-tables). A row that apply cannot hold becomes a [refused row](../../algorithms/sync/README.md#refused-rows), and apply goes on.
- Each domain that defines recovery has a restorer. A restore inserts a new row with a new id and its retained values, as ordinary local writes.

Device-local state never replicates. This is a privacy boundary as well as a design rule:

- Device preferences, such as Chat provider instances, remembered composer selections, working folder provider preferences, and panel sizes.
- Focus execution and adaptive state, and active segments. A run stays local until it closes.
- Raw distraction usage samples and the distraction runtime snapshots.
- The multiline terminal paste confirmation, so a peer cannot remove the prompt.
- Chat provider configuration, executable paths, provider homes, and process state, as [Chat security](../security/chat.md) defines.

### Projects

- Projects replicates, including group deletion and the event defaults of groups and of events without a project. Project, group, and custom emoji images travel as the `project-icons` asset class.
- A deleted project, section, status, or task with edits the deletion missed is offered for recovery. A deleted group is not offered, because its projects stay.
- A restored row comes back with its deleted descendants and its links to Calendar events that still exist.
- A restored project brings back the Notes pages and folders deleted with it. It gets a new managed working folder, which takes back the old directory when its name is still free.
- A restored task whose section or status is gone moves to the first one of its project. A restored dependency that would close a cycle is left out.
- A section, status, or task whose project is gone is refused. Its offer stays, to be discarded or restored through the project.

### Calendar

- Calendar replicates, including task and event links. Applied rows rebuild iCalendar projections and refresh the Focus Calendar context.
- A deleted event with missed edits is offered for recovery. It returns to its calendar, or to Local when that calendar is gone.
- A removed calendar is not recreated. The user gets it back by adding or subscribing to it again.
- Preserved iCalendar source rows can only be discarded, because they come back when the user imports the file again.

### Distraction rules, usage, and block events

- Distraction rules replicate. Edits resolve silently, because they are low-stakes toggles. Applied rules republish to the desktop blocker, the browser host, and Android like a local edit.
- A deleted custom category or usage limit with missed edits is offered for recovery under a new id.
- Usage replicates as one daily total per device, source, and local date, never as raw samples. Each device writes only its own totals, so totals merge by maximum without conflicts.
- A device flushes stale totals on desktop exit, when Android moves to the background, and before a vault snapshot.
- Limits add the totals of other devices to the samples of this device. Simultaneous use on disconnected devices can briefly exceed a combined limit.
- Block events replicate with the Focus run they happened in, and an event without a run publishes at once. Events never change after they are written. Deleting a run deletes its block events on every device.
- Each phone publishes the names and packages of the apps its picker offers, so every device can write mobile rules and limits. The phone writes the list only when it changed. An empty listing never replaces a stored list. Lists go only to the devices of the vault, never to a shared space, and readers skip the list of a removed device.
- No process other than the app writes the vault. The native messaging host writes only a device-local spool, and the app moves its events into the vault.

### Focus

- Focus history replicates. Every device runs Focus and owns its own runs.
- A run replicates only once it is closed, with its segments and run events in one seal. Open runs and heartbeats capture nothing.
- A replicated operation never changes or deletes an unpublished local row, in Focus or any other domain with a [publication](../../algorithms/sync/README.md#publication) rule. The row keeps its values until its device publishes it.
- Each device publishes one activity row, written on start, phase change, pause, resume, stop, and the answer to a control request. The row expires 10 minutes after the planned phase end, or 30 minutes after a pause began.
- A device starts no second run of an occurrence that a fresh activity row of another device runs, unless it takes that run over. [Focus authority](../../algorithms/pomodoro/focus-authority.md#one-run-per-occurrence) owns the rules.
- A device asks another device to change its run through its own control request row. The executing device answers in the companion document of its activity row. [Focus authority](../../algorithms/pomodoro/focus-authority.md#control-between-devices) owns the rules.

### Notes

- The Notes structure, databases, comments, suggestions, and assets replicate. Asset bytes travel with their rows.
- Block content merges as one group. Concurrent edits to the text of one block surface a conflict and do not merge by character. Text merging is planned ([Merge bases](../../algorithms/sync/README.md#merge-bases)).
- Remote rows refresh derived Notes state and indexes. A mention already due on arrival settles as delivered without a notification.
- After an apply, each device runs the Notes structure repair in [Notes and Projects](../schema/notes-and-projects.md#sync). An open page reloads around unsaved local edits.
- Title, block text, value, discussion status, and comment body conflicts resolve on the page, as [Editor](../../features/notes/editor.md#persistence) describes. Property and template conflicts keep the displayed version.
- Restoring a page, block, discussion, comment, data source, or template brings back its deleted descendants, out of the trash. A descendant that no longer fits, such as a value whose property is gone, is left out.
- A row whose parent, block, or discussion is gone is refused. Discard always closes the entry.

### Chat

- Chat replicates identity, agent settings, conversations, channels, channel notes, memberships, standing and remembered approvals, messages with their attachments, references, and reactions.
- A concurrent removal, revocation, or narrowing always wins over a concurrent widening, so sync never restores access a device took away. [Chat](../schema/chat.md#authorization-revisions) owns these rules.
- Profiles, channel details, message text, and channel note wording surface conflicts.
- Chat archives participants, agents, channels, and messages instead of deleting them. These rows are deleted only with their project.
- A deleted Chat row is never restored, so its recovery entry can only be discarded. A restored project starts with a new, empty default channel. The entry lists lost text, such as offline posts in a deleted project, so the user can copy it first.
- A post written offline can take an order key below the read cursor of another device, which then counts it as read.
- A message reference names only a target in its own space or a containing space. Every replica refuses a reaction that anyone but its named person adds or removes.
- Chat behavior preferences replicate with the portable preferences.
- Execution stays on the device that runs the work. An enrolled phone answers its approvals over the LAN, as [Exchange](exchange.md) describes.

### Vault access and enrollment

- Every device opens its vault read-write. Enrollment never makes a vault read-only.
- One process at a time opens a vault, because two processes would each run the engine on one database. A process holds an exclusive advisory lock on `vault.lock` until it switches vaults or exits.
- Another Ganbaru app on the same folder, such as a development build, is refused with a localized error. A replacement keeps the lock across the swap.
- On a file system that refuses locks, the vault opens anyway, and Data settings warn about it. Backups and snapshots never carry `vault.lock`.
- Pairing and every copy check the migration set. Devices whose schemas differ must run the same app version first.

## Capture and sealing

Capture:

- Capture triggers record changed rows and field groups in the same transaction as the domain write. So imports, restores, background jobs, and every command are covered without per-command code.
- Value guard triggers refuse a local write that breaks operation bounds, so any locally valid row seals into a valid operation.
- Published row keys are never reused.
- When a table starts to replicate, vault open seeds it once: it captures every existing published row as a create.
- A local delete on a table that holds deletes stays unsealed for at most 10 seconds, so domain Undo can restore it. See [deletion holds](../../algorithms/sync/README.md#deletion-holds).

Sealing:

- The sync service seals pending captures into signed operations from current row values. It seals after a short debounce, before every exchange, and before snapshot preparation.
- Saves never wait for sealing or the network.
- Applying remote operations first seals the captures of the rows they touch, because repairs read merge state only.
- Seal and apply transactions are bounded, so a receiver applies a large seal over several transactions.
- Sealing runs only while the vault syncs and a writer exists. A vault syncs while it has another enrolled device, a server, or a shared space.
- A standalone vault keeps at most one capture per changed row and seals them when it first syncs.

Apply groups keep changes that are only valid together in one transaction. Examples are a cascaded deletion with its root, and a closed Focus run with its segments. A receiver applies nothing of a group until it stores all of it. The reason: repairs must never see a partial state, such as a create before the change that frees its unique value. Larger sets form chains, and repairs wait until a whole chain applied. [Apply groups and chains](../../algorithms/sync/README.md#apply-groups-and-chains) owns the bounds and ordering.

Duplicate repair reads a class index that derives from merge state, so its cost follows the changed rows, not the table size. [Sync schema](../schema/sync.md) owns it.

A process runs one sync pass at a time, from the app service, a headless pass, or the seal before a vault transition. Android background work runs the headless pass, which needs no Tauri runtime.

## Conflicts, recovery, and controls

### Convergence and conflicts

- Valid operations converge to identical replicated state on every replica, whatever the delivery order. Causality decides supersession, and clocks only choose the displayed value among concurrent versions.
- Sync status names a device whose edits carry clocks more than five minutes ahead, with a prompt to check its date and time. Those edits win concurrent changes until the clocks agree.
- Surfaced groups, such as a Quick note title, keep concurrent versions as a conflict with a resolution. Other groups resolve silently and deterministically.
- A deletion concurrent with edits keeps those edits as a recovery entry, which the user restores as a new row or discards. The entry is rooted at the topmost deleted row and carries its descendants.
- A row removed under a derived key is never offered for recovery. Adding the same key again is the recovery path.
- Resolutions, restores, and discards are ordinary writes, so they replicate like any edit. A failed restore leaves the entry open.
- The Quick notes trash purge is a deletion like any other.

Status reports conflicts and recovery entries per replicated table. The app refuses restore and discard for a table without a restorer. Each domain may give its own conflict and recovery copy, and other domains use neutral sync copy.

### Sync controls in Data settings

Data settings show the sync state, role, last exchange, pending and waiting changes, held operations with reasons, conflicts, and recovery entries. They offer Sync now and Pause.

- Pause is device-local and asks for confirmation. It stops exchanges and keeps sealing.
- When sync is paused, or a computer keeps its devices off the local network without a server, the sync rows dim. The recovery kit row stays active, and the top bar icon shows sync is off.
- When sync runs but reaches no other device, the icon shows the same without dimming anything.
- The device list marks a device that stopped answering and shows when it last answered.

Status counts this device's changes that the anchor has not confirmed, and the age of the oldest one. An enrolled device shows since when the anchor stopped answering. When the oldest unconfirmed change is 30 days old, an enrolled admin desktop suggests taking over the anchor.

### Devices, roles, and quarantine

Data settings list the enrolled devices with their role (admin or member), the anchor, removed devices, and quarantined devices.

- Any device can quarantine another live device except the anchor, and lift the quarantine later.
- On an admin desktop, quarantine also proposes removal. Lifting the quarantine does not undo a removal that the anchor applied.
- An enrolled admin desktop can propose removing a device. The coordinator removes devices it paired directly, and proposes removal only for a server.
- The coordinator can make a member desktop an admin.
- An enrolled admin desktop can take the anchor in a planned handover. The coordinator can too while a server anchors.
- Admin controls never appear on members or Android.
- A removed device shows that copies already on it cannot be erased.

### Proposals and late changes

Proposals wait in an outbox that Data settings list with their state. A refused proposal shows the anchor's reason.

- An anchor that does not know a proposal's entry kind answers that the entry is newer. That answer is never final: the proposal waits for the anchor to update and never lapses by age.
- A lapsed people change of a shared space shows beside its member list. One action proposes it again while it still fits the space.

Late changes list what each removed device did to a row. An admin desktop keeps or discards each one, and a discard asks for confirmation.

- Keeping applies the late values with the local writer before the decision is proposed.
- Values that would not pass validation on a peer can only be discarded. So can changes to rows only the removed device may write.

### Recovery kit and anchor takeover

- An admin desktop shows the recovery kit code it still holds until the user confirms saving it by typing its last group.
- It can print the code with its QR code, or save it as a text file readable only by the current user. Printing keeps the code out of browser storage, logs, and the clipboard.
- The anchor desktop can also make a recovery key, which leaves the printed kit working.
- Any live enrolled desktop can replace the printed kit by entering its code behind a confirmation.
- A desktop that is not an admin can enter a kit code while its last exchange succeeded. Other devices are told that only an admin computer manages the kit.

When no pass in the current app run reached the anchor, desktops offer a takeover behind a confirmation:

- An enrolled admin desktop offers to take over the anchor.
- An enrolled desktop that is not an admin offers to take it over with a kit.
- Each offer can also quarantine the lost anchor and propose its removal.
- The planned handover stays offered, because it still works while the coordinator answers.

Each open contest shows a card with its cause, the anchor, each candidate, and the held devices. A contestant can yield, and the anchor can object or withdraw an objection, each behind a confirmation. On desktops, the kit form in a contest lets the user pick where the kit continues and review the devices to remove. Flooders and forked writers are marked.

### Reset sync state

Reset sync state runs from a confirmed settings control, only on the coordinator or a device outside sync. It recovers a vault whose sync state the current build refuses. A device outside sync that lost its pairing key, phones included, also resets this way.

Reset does these things:

- It removes every device enrolled for the vault.
- It clears every engine table and keeps domain rows.
- It removes this installation's writer record, anchor pin, discovery keys, carry-forward bundle, and proposal outbox in every space, shared ones included.
- It keeps this installation's device key, root secret, admin key, any recovery seed still waiting, and stored kit public keys. So Reset is not a remedy for keys copied from this computer.

After Reset:

- The next pass founds a new charter and republishes every current row.
- Every other device pairs again, because it pinned the old charter. The new anchor refuses proposals signed for the cleared log.
- Changes a device never sent before the Reset may not come back with its carry-forward bundle.

Shared spaces stay with their other members. This device leaves them and keeps the rows of their projects as a personal copy, which the new personal log republishes. Binding the space again with the same charter re-homes the copy.

**Implementation gap:** nothing binds the space again automatically yet. The charter must come from another person's device that kept the space. This is planned with cross-person membership.

## Bootstrap, assets, backup, and compaction

Bootstrap transfers a consistent whole-vault snapshot with the full operation log over the LAN, followed by incremental operations. The receiver stages and validates the snapshot before atomic activation, as [Snapshot copies](enrollment.md#snapshot-copies) and [Replacing and recovering vaults](enrollment.md#replacing-and-recovering-vaults) describe. A phone with a different vault keeps it as a recoverable backup. Combining vaults needs an explicit import preview.

Copies come from these sources:

- A first copy comes from the coordinator alone, because the log that names the other members arrives with it.
- A later copy comes from the coordinator first, then from any member desktop that the log shows as enrolled, not removed, and not quarantined. The device dials it pinned to the certificate that enrollment recorded.
- A member serves a copy only to a device that its own log admits, asking for itself, one device at a time. Phones serve no copies.
- No listener serves a copy to a device that an anchor handover contest holds. The receiver moves to its next source.
- A running copy rechecks the log regularly and stops for a device that was removed or held during the download. A log that cannot be read lets the copy continue.

### Checkpoints for shared spaces

A person invited into a shared space starts from a checkpoint instead. The anchor, or a device of a person who holds `manage_members`, packs the space's charter and every signed operation of the space. It seals the checkpoint to the invited device's encryption key and signs it with its device key. `ganbaru-sync-contracts` owns the layout.

A checkpoint carries full history, because compacted versions carry no signature that proves who wrote them. So a source that compacted operations of the space builds no checkpoint. Neither does a space bound over parent rows that its baseline has not restated yet. Child spaces come as separate checkpoints.

Import treats every byte as hostile and runs in one transaction:

- The charter must hash to the digest that the invitation names.
- Every operation passes the same checks as an exchange: signatures, chain links, enrollment, scope containment, write rules, and removal cutoffs.
- A key or scope root that already lives on the device aborts the import.
- The resulting log must enroll the builder with the key that signed, and the importing device with its own key.

The member listener serves a checkpoint only to a device that its log enrolls in the space, with no removal pending, and not held. It seals to the key that the log certifies for that device, never to a key that a request names.

When the joiner cannot reach the anchor, the sealed checkpoint can travel through the space's relay under a one-time grant:

1. A device that may build the checkpoint uploads it under a random locator and the digest of a fresh fetch secret.
2. The inviter sends the locator, the secret, and the checkpoint digest and size to the joiner in a sealed mailbox message.
3. The joiner fetches the checkpoint once by the secret and checks it against the sealed digest and size. Then it imports it like a direct fetch.

A relay failure spends the grant and leaves the join waiting, so a relay cannot end a join. The relay comes from the inviter-signed invitation, never from the grant. Grants stay in memory, so after a restart the join waits for the inviter to grant again.

A joined space is usable only after an exchange with the anchor that the imported log names. The reason: a checkpoint from a manager who was removed since can be a stale prefix of the log. Until that anchor reports a head that extends the imported head, the space has no writer and exchanges only authorization records.

### Managed assets and compaction

Managed assets use immutable identities, authenticated hashes, bounded resumable chunks, verification before publication, and atomic publication. Filenames are metadata and never choose destination paths. Structured data syncs automatically, and [Exchange](exchange.md) owns asset transfer. Encrypted manifests and download and offline controls are planned.

Compaction requires acknowledged checkpoints. [Exchange](exchange.md) owns operation body compaction.

Asset collection runs one sweep per vault per day over every registered asset class. It deletes a file only when all of these are true:

- No live row, retained version, undecided late change, or displaced version references the file.
- No device-local row names the file through a manifest-declared asset column.
- No transfer touched the file within a day, and the file is older than a day.

The sweep and every whole-vault archive share one process mutex. So an archive never reads a half-collected asset set.

### Encrypted backups

Backups are encrypted whole-vault archives, and `ganbaru-sync-contracts` owns the layout:

- A random file key seals fixed-size chunks with XChaCha20-Poly1305. Each chunk is bound to its position, so truncation, reordering, and swapped chunks fail authentication.
- The header wraps the file key under the current space epoch key, so any enrolled device opens the file. It also wraps it under the recovery kit's encryption key, so the kit alone opens it on a fresh install.
- A vault outside sync writes a backup that only the kit opens. A vault without a kit cannot write a backup.
- The app reads no plaintext backups. The Android replaced-vault copies are the only plaintext archives, and they stay app-private.

Backup creation reads a consistent snapshot and never puts plaintext on disk outside private staging. Startup sweeps staging that a crash left behind. Archives leave out hidden entries directly under `projects/`, because Git and coding agents read configuration from hidden folders in a parent folder. They also leave out the files of [bulk asset classes](exchange.md#managed-assets-in-exchange).

A backup file has no origin authentication: anyone with the recovery public key can write a file that the kit opens. So restore treats the file as content, never as authority:

- Restore refuses a backup whose database schema differs in any way from the current migrations, so a forged trigger cannot act.
- It clears the device-local sync rows of the restored file.
- The backup's log grants nothing on its own.

Restore has two outcomes:

- **In place:** only when neither log has another enrolled device, and the backup names the same charter and recovery public keys as the active vault. An in-place restore follows the rules in [Carry-forward across replacement](enrollment.md#carry-forward-across-replacement).
- **Independent copy:** every other restore. The copy has a new vault id, fresh sync state, and no recovery kit, person identity, or contact card. Desktop opens it from a folder the user chooses, and Android replaces its active vault.

An Android device that is enrolled refuses a restore and asks the user to restore on a desktop or leave sync first. No restore brings back credentials or installation state, rewinds acknowledgements, or resurrects tombstones in a live space.

Automatic backups are a per-device setting that never replicates. It is off by default and needs a recovery kit.

- The app writes a backup every six hours, daily, or weekly while it runs. It writes a missed backup soon after the next start.
- A failed attempt is retried and shown in Settings > Sync.
- Vault writers keep running during the backup.
- Desktop writes by default to a folder beside the vault, named after it with ` Backup` appended. Android writes to a Documents folder of the same name. The user may pick another folder outside the vault.
- The folder keeps the five newest automatic backups of the vault and touches no other file.

Vault replacement fences writers within one process, and `vault.lock` keeps other processes out, as [Vault access and enrollment](#vault-access-and-enrollment) describes.
