# Sync

**Status: Partial.** This document defines how the devices of one person sync a vault, and how shared spaces extend sync to other people. Every device writes the whole vault, and there is no vault owner and no read-only copy. Concurrent replication, LAN enrollment, anchored authority, the relay, the anchor server, and sharing are implemented in source, with physical acceptance pending. Text merging is planned.

Current status:

- **Replicated domains:** Quick notes, portable preferences, user themes, contacts, the Music library, Projects with working folder bindings, Calendar, distraction rules, daily distraction usage totals, distraction block history, and closed Focus runs with device Focus activity.
- **Replicated Chat content:** Chat organizational content: identity, agent settings, channels, conversations, memberships, messages, scheduled messages, work assignments, daily agent usage, and the provider status of each desktop.
- **Replicated Notes content:** the Notes structure and databases: folders, pages, page aliases, blocks, databases, properties, values, views, templates, comments, suggestions, and assets.
- **Delivery:** these domains replicate concurrently as signed operations, through the coordinator desktop and directly between members on the LAN.
- **Conflicts:** a domain surfaces conflicts and recovery entries where it defines them. Contacts resolve silently by fixed precedence.
- **Authority:** enrollment, removal, roles, and anchor handover follow an anchor-sequenced authorization log. The log has admin keys, a recovery kit, removal cutoffs, and late changes. This is implemented in source.
- **Enrollment:** secure LAN pairing through one administration desktop gives each device a whole-vault snapshot copy to start from.
- **Beyond the LAN:** a self-hosted relay or an always-on anchor delivers changes. This is implemented in source, with physical acceptance pending.
- **Sharing:** shared spaces share Notes pages, projects, Chat channels, and Chat conversations with other people. This is implemented in source, with physical two-person acceptance pending.
- **Acceptance:** physical multi-device acceptance is pending.
- **Planned:** text merging.

This contract syncs the devices of one person. Sharing with other people, released for Notes pages, projects, Chat channels, and Chat conversations, follows the people rules of the authorization log below. The phone must give full offline access to portable Notes, Projects, Calendar, and other synchronized content. Each device runs its own Focus sessions, and no device controls another. [Focus authority](../algorithms/pomodoro/focus-authority.md) owns the execution and evidence rules.

Related documents:

- [Sync engine decision](../architecture/decisions/sync-engine.md) explains why the engine is built this way.
- [Sync topology and authority](../architecture/decisions/sync-topology-and-authority.md) explains why one anchor per space orders authority.
- [Sync merge rules](../algorithms/sync/README.md) owns merge semantics and worked examples.
- [Sync schema](schema/sync.md) owns the engine tables.

## Implemented device enrollment and snapshot bootstrap

Adding a device pairs it and gives it a whole-vault copy, including the operation log, to start from. After that, every domain replicates concurrently and every device writes. There is no vault owner, write transfer, or read-only refresh.

### Pairing and transport

The administration desktop runs one embedded coordinator for the vault. The coordinator serves up to 32 enrolled desktops and phones. It listens on every local IPv4 and IPv6 address, so a new lease or network needs no restart.

- Phones join when they scan a short-lived, single-use QR invitation. Desktops paste the complete textual invitation. The QR form is a compact binary projection, because module density limits reliable scanning distance.
- Every device authenticates with its own certificate and pins the coordinator fingerprint from the invitation. Mutual TLS protects all later traffic.
- The connection accepts only TLS 1.3. The coordinator admits a client certificate only when it is byte for byte the certificate of a device it enrolled or revoked, with no certificate chain.
- Device certificates are self-signed, carry a fixed common name that names no device, and are trusted only by pin. Their validity dates never decide trust, so a long-enrolled device never expires.
- A certificate fingerprint has one form everywhere it is scanned, stored, or received: the SHA-256 of the certificate as 64 lowercase hex characters. Pins compare exactly. Any other spelling is rejected, not normalized, so two encodings never name one identity.
- There is no account, hosted service, relay, internet traversal, or general remote procedure interface. The one read of application data outside replication is the bounded Chat live execution read in [Exchange](#exchange).

An enrolled device reaches the coordinator through every address it knows, not only the one in the invitation:

- Each sync state carries the reportable listener endpoints the coordinator has now, at most eight. The order is private IPv4, IPv4 link-local, unique local IPv6, global IPv6, then overlay. The device stores them with its coordinator pin.
- A dial tries the last endpoint that answered, then the reported ones, then the invitation endpoint. Each candidate follows the same address policy as any other dial target.
- The dial starts the next candidate whenever the pending ones have not finished within 250 milliseconds. The first candidate that completes the pinned handshake wins and becomes the last endpoint. So a coordinator address change costs one slower dial, not a new pairing.

When every candidate fails, the device uses DNS-SD discovery. [Network and privacy](security/network-and-privacy.md) owns the advertisement, its hourly member tag, and the browse limits.

- The charter names the first discovery key, and every removal names a fresh one, so a removed device stops recognizing advertisements. Each sync pass keeps the current and the replaced key in a device-local file, and devices browse for the replaced key for 24 hours after they first see the rotation.
- An enrolled desktop browses only after a sync pass has read the discovery key. It dials the discovered endpoints it has not tried yet, under the same address policy.
- Discovered endpoints stay dial candidates in memory for 10 minutes and are never persisted. Only an endpoint that answers is stored, as the last endpoint.
- An Android background pass that reaches no candidate browses, then runs one more pass with the discovered records. The foreground app on Android does not browse.

An invitation alone enrolls nothing, because an invitation can leak:

- The enrolling device and the coordinator both show a confirmation code. The code derives from the invitation id and both certificate fingerprints, so another device that holds the same invitation shows a different code.
- The coordinator verifies the request. It persists no peer and sends no vault data until its user approves on the screen that shows the code. That screen replaces the open QR invitation.
- One request waits at a time, for up to 120 seconds.
- Declining spends the invitation. A timeout or a closed connection keeps it. Creating a new invitation cancels the waiting request.

Enrollment is idempotent for the same device identity and coordinator. An enrolled client must leave sync before it accepts an invitation from a different coordinator, vault, or certificate.

A device id derives from the TLS certificate of the installation. A reinstalled app has a new device identity. So does an app outside sync that lost its TLS key and replaced it. The new identity stays a separate membership until the user removes the old entry.

At startup, the app replaces a lost identity only when every vault the installation knows releases it. A vault releases it when it takes part in no space, or only in a personal space that this installation founded and anchors with no other device, person, or server. Any other vault, and any vault the app cannot read, keeps the id. The app then reports the lost key until the user resets sync in that vault. A lone vault is founded again under the new id.

Memberships are device-local and recorded per vault. Only the enrolled devices of the active vault count, so a new or switched vault starts with no other devices. Enrolling a device under another vault replaces its earlier membership. At the stored limit, enrollment first revokes the oldest memberships of other vaults.

Device labels follow the display text rule in `ganbaru-contacts`, which person names are meant to share:

- Labels are bounded. They reject control characters, directional marks, embeddings, overrides and isolates, and invisible separators. The zero-width joiner and non-joiner stay valid, because emoji and several scripts need them.
- Enrollment rejects an invalid label before it spends the invitation.
- On load, the app rewrites a stored label that fails the rule locally. It removes the offending characters, or uses the device ID when nothing remains. Labels are unsigned display data, and the pairing should keep working.
- If the saved pairing state still does not load, adding devices is disabled for that run with a visible reason. The app keeps running, and the vault stays writable.
- The user can give any device another name in Settings > Sync. The name is a portable preference keyed by device ID, and it follows the same display text rule. It wins over the enrolled label on every device. Clearing it shows the enrolled label again.

On Linux, when an active host firewall blocks the coordinator, the app explains the request and opens the authorization agent of the operating system. The app never receives the administrator password.

- Installed Debian, RPM, and AUR packages use a named PolicyKit action. The action runs only a separate root-owned helper binary with no GUI libraries, and the helper revalidates every argument. Development and portable builds use a generic authorization fallback.
- The action asks for the administrator password on every run and never reuses an earlier authorization, so no other process in the session can run the helper silently. Each grant or removal gives all its rules to one helper run, so it asks once.
- The app and the helper run authorization and firewall commands only from fixed system paths that only root can replace.
- The app manages only its own rules. It adds them for every IPv4 and IPv6 address the coordinator reports, in every active firewall that filters that family. Under UFW a rule is scoped to the interface, and under firewalld to the zone of that interface.
- A listener rule admits TCP 43821 in production and 43822 in development, so both can run. For a LAN address, it admits the connected network of that address to that network. For an overlay address, it admits the whole overlay block on its own interface. A unique local IPv6 address on an interface without a default route counts as an overlay address.
- A discovery rule admits UDP 5353 to the multicast DNS group, from the connected IPv4 network or from IPv6 link-local addresses. Overlays get no discovery rule. A failed discovery rule never blocks adding a device.
- The opened source range never extends past the block that holds the local address: the private, link-local, unique local, or overlay block, or the /64 of a global IPv6 address. This is the same address rule as for LAN sync dial targets. The app narrows a broader connected route to that block.
- The helper accepts no other port, protocol, destination, or source. It grants a global IPv6 source only when it is the /64 of one of the host's own addresses. The helper reads those addresses itself and does not trust the caller.
- The app records each rule before it applies it, so removing access also removes a rule whose grant failed or was interrupted.
- Rules match addresses, not networks. So the app records the networks on which the user allowed each rule. It identifies a network by the hardware address of the default IPv4 gateway of the interface, and the IPv6 rules share that identity.
- On another network that reuses the same addresses, the coordinator closes LAN connections on both families before the TLS handshake. It does this until the user allows that network, which needs no administrator authorization. A network without a resolvable gateway counts as allowed.
- The app never disables the firewall. The user can remove its rules from Data settings.
- Removing the installed package removes every rule the app added. The package finds the rules by their shape in each firewall, not in per-user state. Upgrades keep the rules.

Every invitation, copy request, and archive declares the LAN sync protocol and a fingerprint of the embedded SQLite migration set. A mismatch is rejected before snapshot preparation, with a request to update both devices. Package versions are included only for diagnosis, because equal versions do not prove an equal data format.

### Snapshot copies

Every device writes every domain, and the engine below merges the changes. A whole-vault copy only gives a device a starting point. A device takes one after enrollment, and again when it fell behind compaction (see [Replacing and recovering vaults](#replacing-and-recovering-vaults)). Every copy follows one bounded path:

1. The serving device flushes its pending distraction usage totals and briefly fences new writes. It drains current writes, isolates database access, seals pending changes, and creates a consistent SQLite snapshot. Writers resume as soon as the snapshot exists. Running Chat terminals keep running, because the serving vault stays intact on disk.
2. The serving device archives the complete portable vault without live WAL or SHM files. The receiver streams the archive into device-local staging.
3. The receiver validates identities, bounds, archive size and hash, paths, and required files. It also checks the current migration set and schema, and SQLite integrity. The hash is the digest of the sender, so it catches corruption, not tampering. Authenticity comes from the pinned mutual TLS connection, and the content checks apply whichever device sent the copy.
4. The receiver fences its own vault and carries forward the changes it has not delivered yet (see [Carry-forward across replacement](#carry-forward-across-replacement)). It atomically activates staging, reopens through normal startup, and acknowledges.

The receiver records the activation before it moves any folder. The next receive or enrollment pass judges an interrupted activation from disk. A copy that took the place of the vault is selected and kept. A copy that did not returns the device to its earlier readiness. The next enrollment pass acknowledges an unacknowledged copy.

A failure or cancellation before activation leaves the vault in use untouched and releases the fence. Running Chat terminals block a replacement, a backup restore, and a database rollback. No new terminal starts while any vault operation holds the vault.

Copy limits:

- The coordinator prepares one copy at a time and offers it for 30 minutes. A member desktop keeps its snapshot for the same window.
- After the window, or when the clock moves back before the copy time, the coordinator releases and removes the copy. After a restart, it serves the stored copy again only while the copy is unexpired and its archive still matches.
- A late activation of a released copy is acknowledged but not recorded.
- A request that finds the coordinator busy keeps polling for up to 90 seconds, then reports busy and changes nothing. A busy member desktop makes the request move on to the next source.
- Each device can start only a fixed number of copies per sliding hour. New requests count, and polls of a pending copy do not. So a device that keeps requesting and cancelling copies cannot keep writers paused.
- Every request gets a new copy, because no change marker can prove that an older archive is still current.

The archive carries only the documented vault layout:

- It holds `vault.json`, the SQLite snapshot, and the skeleton directories `projects` and `assets` with their contents.
- Directly below `projects`, it holds only folders whose names do not start with a dot. Git and providers search the parents of a project folder for configuration.
- Creation leaves anything else out, and extraction skips it with a log line instead of failing. Activation moves the own entries of the receiver outside that layout into the new vault. So a planted `.git` or provider folder at the vault root never arrives, and local files there are never lost.
- Managed project folders travel whole, including `.git` and provider configuration, because Git-kind working folders and checkpoints need them. The internal Git of Ganbaru never runs repository-defined programs.
- User Git actions and provider launches follow the device-local, digest-keyed folder trust in [Chat security](security/chat.md#git-and-hosted-clis). A round trip with unchanged content asks nothing, and changed or new content asks once.
- These stay device-local: external music and project folders, credentials, executable and provider paths, operating-system permissions, the active-vault pointer, device keys, pairing records, and live process state. Chat provider configuration and runtime approvals also never travel in the archive.

An enrolled device keeps its copy and writes it whether or not the coordinator is reachable. While its copy is missing, the enrollment loop retries every 30 seconds, and the device reports that it needs a first copy. A phone starts its first copy as part of joining. When its vault holds data, the user first confirms the replacement. Otherwise a copy never starts by itself, because it replaces the vault in use. After activation, Android reruns startup reconciliation: it rebuilds Calendar notification schedules and republishes distraction rules. Later changes reach the device through incremental sync. A whole-vault copy is an explicit operation, and it must never run after every mutation in place of incremental sync.

### Replacing and recovering vaults

Adding a device never merges two independent vaults. Every enrollment starts with a snapshot bootstrap. The new device copies the synced vault from the coordinator in one confirmed action, before it exchanges any operation. The coordinator serves its own copy, because every domain the snapshot carries is current there. The confirmation states where the device keeps the vault in use.

On a computer:

- The synced vault goes into a folder the user may choose while adding the device. A chosen folder must be missing or empty.
- Without a choice, it uses the default platform folder when that folder is missing or empty. Otherwise it uses an empty sibling named after the vault, numbered when the name is taken.
- The previous vault folder is never touched and stays in the vault picker. The chosen folder stays in native state and never comes from the webview.
- When a computer replaces a folder that holds another vault, it keeps that folder whole beside the synced one. Desktop never takes the Android path below.

On Android:

- A vault other than the synced one is first written as a portable backup into the app-private replaced-vault set. The set keeps the two newest backups.
- Settings > Sync lists them with Restore, Export to Downloads, and Delete.
- Restore places the copy like a restored backup. It is refused while the phone is enrolled, as the enrollment status reports it.
- Export seals the copy as a `GBBK` backup of the space of the replaced vault, with no epoch key, to the recovery kit of the vault in use. So the plaintext copy never leaves app-private storage. Another device restores it with that kit as an independent copy.
- While the vault in use has no kit, Export is refused until the user creates one in Settings > Sync. Restore still works.
- When that backup cannot be written, the enrollment is refused with a storage message. The device discards the replaced folder only after the backup is written.
- An untouched Android starter vault is replaced without a backup. Only native code decides this. A device-local record names the vault the app created during first-use onboarding. Entering the app with that vault, or selecting any other vault, clears the record for good.
- Adding a device does not need the starter vault: any Android vault may be replaced this way.

Once the synced vault is active, enrollment is scoped to its vault ID. While another vault is open, the device neither receives nor serves copies. The coordinator serves copies only of the vault it has open. So switching vaults pauses enrollment and does not retarget it.

Every device keeps what a copy replaced:

- When an activation replaces the same vault, its database moves into the device-local `.database-rollbacks/` set as a replacement copy. It is not deleted. The set keeps a bounded number of the newest replacement copies, apart from reset copies.
- A replacement is flagged when it holds less than half of the data it replaces, once the previous vault holds at least a megabyte. Data means used database pages plus files in the vault layout. The replacement is still accepted.
- A flagged copy keeps the whole previous vault, and a notice appears on that device at startup. Settings > Sync restores it in one action or dismisses the notice.
- Flagged copies have their own bound, so ordinary replacements never push them out. Dismissed flagged copies age out after a month.
- Restoring replaces only the database of this device, as a backup restore does.
- An active anchor with other live devices cannot restore a copy whose selected authorization head differs from its live head, because members already follow entries the copy lacks. The anchor first hands the anchor role over or removes those devices.
- A live database that the app cannot read does not block a restore, because damage is the main reason to roll back. The restored anchor rules below apply.
- A member, a sole device, or an anchor whose head is unchanged restores freely. Its own proposals survive in the device-local outbox and are sequenced again. A member that falls behind compacted history takes a fresh copy.
- A failure to measure or retain never deletes data. The device keeps the previous folder as a visible sibling instead.

Removing a device never merges or discards a copy. Any device, the coordinator included, can be removed while it is unreachable. The coordinator keeps a bounded revocation record. On reconnect, the coordinator denies the removed device, which clears its enrollment and keeps its copy writable. Network and TLS failures never clear membership. If the coordinator is permanently lost, an explicit recovery action removes this device from the coordinator and every peer. The device keeps its copy as a standalone writable vault, and the copies do not merge.

A snapshot copy is deliberately not the concurrent synchronization system. It has no conflict resolution and never runs in both directions. The replication engine below owns merging.

## Implemented concurrent replication

**Status: Implemented** in source for Quick notes and their tags, portable preferences, user themes, contacts, the Music library, Projects with working folder bindings, Calendar, distraction rules, daily usage totals, and block history, Focus history with device activity, Chat organizational content, and the Notes structure, databases, comments, suggestions, and assets. Physical multi-device acceptance is pending. These documents own user-facing behavior: [Quick notes](../features/quick-notes.md), [Themes](../features/themes/README.md), [Contacts and invitations](../features/collaboration/README.md), [Music](../features/music/README.md), and [Calendar](../features/calendar/README.md). [Network and privacy](security/network-and-privacy.md) owns the network surface and key storage.

The engine also divides a vault into spaces:

- Each replicated row has one home space.
- A seal publishes only rows of the space it seals, and a replica applies an operation only to rows of its space.
- An anchor-sequenced bind moves the rows under a project, a Notes folder or page, or a Chat channel into a shared space. The log of that space then restates the moved rows as baseline operations, so members without the log of the parent receive them.
- A fresh root is a channel or conversation that its device holds back from its creation. It binds into its child space before any of its rows seal into the parent, as [fresh roots](../algorithms/sync/spaces.md#fresh-roots) describes.

**Status: Implemented** in source: the share command founds a shared space for each scope kind a release shares. [Spaces and binds](../algorithms/sync/spaces.md) owns the rules and their known gaps, and [Collaboration space decisions](../architecture/decisions/collaboration-spaces.md) gives the reasons.

### Table classes and domains

General rules:

- Every table has an explicit class in the engine manifest: replicated, owned children, derived, local, or engine. A test fails on any unclassified table or column, and an unknown table never replicates.
- Domains may register [materialize hooks](../algorithms/sync/README.md#materialize-hooks) that keep hook columns and derived tables current after remote changes.
- Owned row ids are unique only within the value of one owner, so a domain mints fresh random ids for owned rows. An operation that gives a second owner an existing id leaves that owner a [refused row](../algorithms/sync/README.md#refused-rows), and apply goes on. See [owned tables](../algorithms/sync/README.md#owned-tables).
- A failed apply that remains, such as a damaged database, fails the pass only after the pass ran its authority actions.
- The manifest is a registry of sync domains. Each domain declares its table id range, its replicated, derived, and local tables, and the policy of every trigger on its tables.
- Replicated tables travel as operations and are writable on every device.
- Local tables and local columns hold device state. They never travel as operations. Snapshot copies empty or reset them and keep the seeded rows every vault needs at their new-vault values. A replacement restores them from the live database of the receiver.

Projects:

- Projects replicates, including group deletion. The images of projects, groups, and custom emojis travel as the `project-icons` asset class. Applied Projects rows notify open Projects windows, which reload what they show.
- A deleted project, section, status, or task with edits the deletion missed is offered for recovery. A deleted group is not offered, because its projects stay and leave every group.
- Restoring inserts a new row with a new id and its retained values, as ordinary local writes. The row comes back with its deleted descendants and its links to Calendar events that still exist.
- A restored project brings back the Notes pages and folders deleted with it. Those in the trash stay there.
- A restored project returns to the group of the placement it left behind, or outside every group when that group is gone. It gets a new placement of its own, and the old placement row is then removed.
- A restored project gets a new managed working folder. The folder takes back the directory left under its name when that name is still free.
- A restored task whose section or status is gone moves to the first one of its project. A subtask whose parent is gone, or whose parent is now a subtask, becomes top-level.
- A restored dependency that would close a cycle with the current dependencies is left out.
- A section, status, or task whose project is gone is refused. Its offer stays, to be discarded or restored through the project.

Calendar:

- Calendar replicates, including task and event links. Applied Calendar rows rebuild iCalendar projections, refresh the Focus Calendar context, and tell open Calendar windows to reload.
- A deleted event with edits the deletion missed is offered for recovery. It is restored as a new event with its owned rows and its links to tasks that still exist. It returns to its calendar, or to Local when that calendar is gone.
- A removed calendar is not recreated. Restoring its offer brings its edited events back into Local. The user gets the calendar back by adding or subscribing to it again.
- Preserved iCalendar source rows can only be discarded, not restored, because they come back when the user imports the file again.

Distraction rules, usage, and block events:

- Distraction rules replicate. Edits resolve silently with no surfaced conflict, because they are low-stakes toggles.
- Applied and restored rule rows republish the rules to the desktop blocker, the browser host, and Android exactly like a local edit. They also tell open Settings windows to reload.
- A deleted custom category or usage limit with edits the deletion missed is offered for recovery and restored under a new id. A category whose name is taken gets the lowest free number from 2. Runtime snapshots stay on the device.
- Distraction usage replicates as one daily total per device, source, and local date, never as raw samples. Usage samples are local: each device keeps its own journal and writes only its own totals. The key carries the device id, so totals merge by maximum without conflicts.
- A device flushes a total at most every 5 minutes while limits are read. It forces every stale total out on desktop exit, when Android moves to the background, and before a vault snapshot, because snapshots empty local tables.
- Limits add the totals of other devices to the own samples of this device. Totals are never deleted, and reads keep the 400 day retention window.
- Desktop usage first enters a bounded device-local spool that drains into the journal.
- Simultaneous use on disconnected devices can briefly exceed a combined limit. A cloned installation that shares a device id undercounts.
- Distraction block events replicate with the Focus run they happened in. An event without a run publishes at once. An event of a run publishes in the seal that closes the run, or at once when the run is already closed. Deleting a run deletes its block events on every device.
- Block events and their single rule snapshot are written once and never change. An event names a segment only together with its run.
- No process other than the app writes the vault. The native messaging host writes the spool only, and the app moves spooled block events into the vault.

Focus:

- Focus history replicates. Every device runs Focus and owns its own runs. Execution and adaptive state stay local.
- A run replicates only once it is closed. Closing it publishes the run with its segments and run events in one seal. Open runs and heartbeats capture nothing.
- A replicated operation never changes, deletes, or adds to an unpublished local row. This applies to Focus and every other domain with a publication rule. The operation stays in merge state so replicas agree, and the local row keeps its values until its device publishes it.
- An active segment never replicates. Closing a run ends its active segment in the same transaction, so a signed `active` status is held invalid. A stray active row on a closed run stays inert.
- Each device also publishes one activity row, keyed by its device id. The device writes it only on start, phase change, pause, resume, and stop. The row expires 10 minutes after the planned phase end while running, or 30 minutes after the pause began.
- Automatic admission skips an occurrence that a fresh row of another device is focusing on. Applied Focus rows refresh the Focus Calendar context and open Calendar windows.
- Concurrent runs on one occurrence stay side by side, because each run belongs to its device.

Notes:

- The Notes structure, databases, comments, and suggestions replicate and are writable on every device. They include:
  - Folders, pages, page aliases, and blocks with whole-group block content. So concurrent edits to the text of one block surface a conflict and do not merge by character.
  - Databases, data sources, properties, options, property values, relation edges, views, and templates, with the content of each template as one snapshot.
  - Comment threads, anchors, comments, reactions, and suggestions.
  - The asset rows of page icons, page covers, and Notes files, with their bytes.
- Remote rows refresh hook-derived parents, block and comment pages, plain text, reminders, and mention candidates. A mention already due on arrival settles as delivered without a notification.
- Remote rows also refresh cached rollups and asset references. An asset row that arrives after the rows that name it refreshes those owners.
- Remote rows drop the search and link index fingerprints, so the next read rebuilds them, and queue page history snapshots.
- After an apply, each device runs the Notes structure repair in [Notes and Projects](schema/notes-and-projects.md#sync). An open page reloads around unsaved local edits.
- Title, block text, value, discussion status, and comment body conflicts are resolved on the page, as [Editor](../features/notes/editor.md#persistence) describes. Property and template conflicts keep the displayed version.
- Every Notes table that can root a recovery entry has a restorer. Restoring a page, block, discussion, comment, data source, or template inserts it with a new id and its retained values, together with its deleted descendants, out of the trash, as ordinary local writes.
- A restored page returns to its data source or the workspace, and keeps its project while the project exists. A page nested in a block returns in place when that block is restored.
- A restored data source returns to its database with its properties, pages, views, and templates.
- A restored block returns to its page in its retained position. A nested page or database comes back with the block that holds it.
- A restored discussion or comment returns to its block or discussion.
- A row whose parent, block, or discussion is gone is refused. A database deleted without its block is refused, because it returns through that block.
- A descendant that no longer fits is left out, such as a property value whose property is gone, or a relation to a page that stayed deleted. Discard always closes the entry.
- Notes text merging is planned ([Merge bases](../algorithms/sync/README.md#merge-bases)).

Chat:

- Chat replicates conversations, channels, channel notes, memberships, AI channel memberships, standing push approvals, and remembered approvals. It also replicates Chat identity and the app and project agent settings.
- A concurrent removal, revocation, or narrowing always wins over a concurrent widening, so sync never restores access a device took away. [Chat](schema/chat.md#authorization-revisions) owns these rules.
- A post written while its device was offline can take an order key below the read cursor of another device. That device then counts the post as read.
- Message attachments travel with their revision as owned rows, and their files travel as the `chat/attachments` asset class. Scheduled message attachments stay with their scheduled message until it replicates.
- Chat rows are editable on every device. Participant and agent profiles, channel details, message text, and channel note wording surface conflicts.
- Chat archives participants, agents, channels, and messages instead of deleting them. So these rows are deleted only with their project.
- A deleted Chat row is never restored, so the recovery entry of a Chat row can only be discarded. So deleting a channel note wins over a concurrent edit.
- Restoring a project brings back none of its Chat rows. The restored project has a new id and starts with a new, empty default channel.
- A recovery entry lists the text of deleted rows that the deletion did not see and that restoring it does not bring back. An example is Chat posts written offline in a deleted project. The user can copy them first.
- Execution stays on the device that runs the work. An enrolled phone answers its approvals there over the LAN, as the [exchange](#exchange) describes.
- Message references replicate with their messages. A channel, task, or Notes page link names only a target in the space of the message or in a space that contains it.
- Message reactions replicate with their messages. Every replica refuses a reaction row that anyone but the person it names adds or removes.
- Chat behavior preferences (`chat.behavior.*`) are portable preferences and replicate with them. The multiline terminal paste confirmation is the exception: it is device scoped, so a peer cannot remove the prompt.
- Chat provider instances, remembered composer selections, working folder provider preferences, and panel sizes live in the device preference file. Like every device preference, they never travel.

Vault access and enrollment:

- Every device opens its vault read-write. Enrollment never makes a vault read-only.
- One process at a time opens a vault, because two processes would each run the engine on one database.
- Before its first pool connects, a process takes an exclusive advisory lock on `vault.lock` in the vault root. It keeps the lock until it switches vaults or exits. Another Ganbaru app, such as a development build pointed at the same folder, is refused with a localized error.
- A replacement locks the staged vault before the swap and releases the old lock after it, so the fence never lapses.
- On a file system that refuses locks, the vault opens anyway, and Data settings warn that another app cannot be detected there.
- Backups and snapshots never carry `vault.lock`.
- Pairing and every copy check the migration set. A device whose schema differs cannot enroll or take a copy until both devices run the same app version.
- Enrollment status reports whether the device is enrolled, the pinned coordinator, and whether a snapshot bootstrap is required or running.

### Capture and sealing

Capture:

- Capture triggers record which rows and field groups changed, in the same transaction as the domain write. The triggers are rendered from the manifest, and a conformance test verifies them against it. So imports, restores, background jobs, and every command are covered without per-command code.
- Value guard triggers enforce operation bounds on every local write, so any locally valid row seals into a valid operation.
- Published row keys are never reused: a deleted key cannot be created again.
- When a table starts to replicate, vault open seeds it before the sync service starts. Vault open captures every existing row that satisfies the [publication predicate](../algorithms/sync/README.md#publication) once as a create, and records the table so later opens skip it.
- A local delete on a table that holds deletes can stay unsealed for at most 10 seconds, so domain Undo can restore the row. See [deletion holds](../algorithms/sync/README.md#deletion-holds).

Sealing:

- The sync service seals pending captures into signed operations from current row values. It seals after a short debounce, before every exchange, and before snapshot preparation.
- Applying remote operations first seals the captures of the rows they touch, because repairs read merge state only. In a touched table whose unique, tree, or acyclic edge constraint reads several rows, it seals every capture except a held delete.
- One seal transaction takes at most 256 operations of at most 16 changes each, and 1 MiB of changes. This also applies to a seal inside an apply. Sealing continues at once while captures remain.
- One apply transaction takes at most 16 operations. It takes no further operation once its operations carry 16 changes. So a receiver applies a large seal over several transactions that each stay within the apply budget.
- An apply whose seal would exceed that budget applies nothing. The service then seals in batches and retries the apply while the captures shrink.
- A captured group equal to its uncontested winner is not sealed again. Merge state keeps a winning value only once, in the domain row, when that row holds it.
- Saves never wait for sealing or the network.
- Sealing runs only while the vault syncs and a writer exists. A vault syncs while it has another enrolled device or a server. Sharing something or accepting an invitation on its desktop turns sync on without either.
- A standalone vault keeps coalesced captures, at most one per changed row, and seals them when it first syncs.

Apply groups keep changes that are only valid together in one transaction. See [apply groups](../algorithms/sync/README.md#model).

- These changes seal first, in operations filled to the wire limits: writes and deletes in constrained tables, cascaded deletions with their root, and a published parent with its `published_with` children. An example of the last is a closed Focus run with its segments and run events. The changes they depend on and repairs seal with them.
- Their operations form one apply group, flagged in each operation header. A receiver stores the group without applying any of it until every operation is stored. Then it applies the group in one transaction, past its caps.
- The reason: the repairs sealed at the end of each transaction must never see a partial state. Examples are a create before the change that frees its unique value, a task nested before its parent moved, or a deleted root whose cascaded rows are still live.
- A group ends at its 64th operation, or at the operation whose bytes reach 1 MiB, whatever its flags say. So every receiver splits a larger set at the same place. A writer that flags every operation holds back only its own later operations.
- A larger set applies as a chain of such groups. For example, a dense Music library refresh of 6,000 items spans about 1.2 MiB in 9 operations.
- A receiver applies no group of a chain until the whole chain is stored and closed. A chain closes at an operation that does not continue, before the cutoff of its writer or an excluded or invalid operation, or at its 256th operation. The receiver then applies the groups in consecutive transactions.
- Between two groups of a chain, a receiver that can seal defers every repair. It lists the rows it materialized as stale, also across a restart. So a state between two groups of one edit never becomes a repair.
- After the last group, each transaction takes back at most 4,096 of those rows, plans them with the rows that reference them, and seals their repairs. A seal continues while rows remain.
- A receiver that can seal starts one chain at a time, and only after it took back the rows the previous chain deferred. So repairs wait for at most one chain, and every deferral ends.
- Of the chains that could start, the chain whose last operation the receiver stored first starts. A per-space storage order decides this, and a wall clock step cannot reorder it. So a paired writer that keeps sending chains with low clocks cannot block the chain of another writer.
- A chain that never closes applies nothing and holds back only its writer. A hold for a newer manifest keeps the chain waiting.
- One transaction for the whole set would take about a minute at the bounds, at roughly 1 ms per change.

Duplicate repair and the class index:

- Duplicate repair reads a class index. Each engine write refreshes the index for its dirty rows, so visibility work per write follows the dirty and contested rows, not the size of the tables.
- The index derives from merge state and travels with it in snapshot copies.
- Tree and acyclic edge derivation runs only for the reference components of dirty and contested rows and of rows refused in that write, because nothing that follows a reference leaves a component. Detach repairs of other components wait for the next write that touches them.
- The class index lists rows by rule position and a digest of their folded values. It records a fingerprint of the duplicate rules and collation folds it was built under.
- The next engine write after those rules or folds change rebuilds the index from merge state. So does the next engine write on a database whose index has no fingerprint. The rebuild rematerializes the rows of every class that starts or stops colliding.
- Reads outside an engine write, such as recovery listings, never write the index. Until the rebuild, they derive the classes from merge state.

Sync passes:

- A process runs one sync pass at a time. The pass can come from the app service, a headless pass, or the seal before a vault transition.
- A headless pass needs no Tauri runtime. It seals, exchanges, applies, and moves managed assets, then returns without a long poll.
- When the app service of the same process runs, the headless pass asks it for a pass and waits up to 60 seconds. It does not run a second pass.
- On Android, background work calls the headless pass through a native entry. It repeats the pass at most four times while the exchange reports more to move.

### Writers

Every installation signs operations with its own writer key. The anchor-sequenced authorization log decides which devices, people, and keys count, and this section owns its rules.

#### Writer keys and records

- Every installation signs with its own Ed25519 writer key. Its installation device key certifies the writer key.
- The certificate binds the writer key, the device key, the device id, and the creation time. A replica accepts it only while the authorization log enrolls that device key and has not removed it.
- A writer's first operation carries its certificate, so certificates travel with the log.
- A device-local writer record holds a sequence reservation and the last committed sequence. The reservation becomes durable before signing.
- At service start and after every database replacement, the service checks the writer record against the operation log. A restored database, a database copied from another installation, or a lost key retires the writer and creates a successor. So one installation never signs a sequence twice.
- Before it derives any key, the service refuses a writer record whose writer id is not in the canonical form this installation writes.
- The writer record, the proposal outbox, the anchor pin, the discovery keys, and a carry-forward bundle are kept per space, in a directory named by the space id. The peer book and the quarantine list stay per vault.
- A space admits at most 64 writers per device over its lifetime and 4096 in total, the bound of a wire version vector. Honest devices mint a successor only after a restore, a copied database, a lost key, or a clone, so the caps sit far above real use. A genesis past either cap is refused as `writer_limit`. The device keeps its changes locally, and status explains the limit.
- An operation lists at most 256 dependencies. When more writers advanced since a writer last sealed, sealing first emits operations without changes that only advance dependencies. It emits them 256 at a time in writer order, so sealing never stops because of how many writers exist.
- Every enrolled installation seals its writer's genesis on its first sync pass after its enrollment arrives, not only when it first captures a change. So the coordinator knows the writer and can count what it applied. A device whose person key is not released yet has no writer.
- Every operation acknowledges its causal context. A writer seals a signed acknowledgement (kind `2`, no changes, and an empty body) at the end of a pass in two cases:
  - It applied a non-acknowledgement operation of another writer beyond its own last context. This happens at most once per 10 minutes.
  - Its newest operation is older than 7 days. The acknowledgement is then a keepalive.
- Acknowledgements never trigger acknowledgements, so the traffic settles.

#### Device keys and key storage

- Each installation creates its Ed25519 device key before pairing and sends it in the pairing request. Desktop keeps it in the operating-system credential store, and Android keeps it in app-private files.
- A device seals nothing until the authorization log it received enrolls it. Its captures stay pending and seal on a later pass.
- Sealing also waits while the person key is unavailable. Status then reports waiting for identity, and the device requests the key from the coordinator, as described in [Contacts and contact requests](#contacts-and-contact-requests).
- Each installation holds one device root secret per vault. It derives the writer key and the admin key of each space from that secret, so it stores no writer or admin key. See [sync encryption](../architecture/decisions/sync-encryption.md#derived-space-keys).
- Desktop keeps the root secret in the operating-system credential store.
- Android keeps the root secret, the device key, the person key, and the device pairing TLS key in app-private files. Backup and device transfer exclude these files. AES-256-GCM seals each file under a non-exportable Android Keystore key and binds it to the vault and key it holds. Sync and person keys use one Keystore key per vault, and the pairing key uses one per device.
- The device id names the vault's device key, root secret, and encryption key. An installation uses a writer only while its certificate names the current id. So an installation with a new id starts with fresh keys and a fresh writer.

Android key rules:

- Android never stores sync or person keys unsealed. When the Keystore is temporarily unusable, it does not write the key, and the pass retries.
- An unsealed key file found at startup may be a copy. An enrolled device first leaves sync, then deletes the file.
- The pairing key starts in the private pairing state file and moves into its sealed file on first use. It stays in the pairing file while the Keystore is unusable.
- A key counts as lost only when the bridge reports a sealed file that it can no longer open. The cause is a lost or permanently invalidated Keystore key, or a damaged file. Error text never counts, and the pairing store matches only its own local key store errors, which carry no remote content.
- A loss counts only after a throwaway Keystore key seals and opens, so an unusable Keystore is retried and not read as a loss.
- A loss stops counting once its Keystore key seals or opens again. For the pairing key, it also stops once its file is removed.

After a key loss:

- A device revoked by its coordinator counts as outside sync, so a loss only removes that vault's keys.
- An enrolled device leaves sync only when it lost its pairing key or the keys of a vault it is enrolled for. It records the reason in the pairing state until it enrolls again. The keys of another vault are removed without leaving sync.
- The device removes the key files of the affected vault and that vault's Keystore key. When an enrolled device lost its pairing key, it also removes the pairing key file and its Keystore key. Other vaults keep their keys.
- A device outside sync whose pairing key is lost creates a fresh pairing identity on its own only when every vault releases the old one. Otherwise it needs Reset sync state and a restart.
- A lost root secret is never recovered, so the next enrollment brings a fresh writer.

#### Owner-bound rows

A row that records one device's own activity is owner-bound. Examples are a daily usage total and a Focus device activity row. Only a writer certified for that device may write it. Reason: replicas merge such a row with no other way to tell a false value from a true one.

- Every replica holds a change from any other device as invalid, which blocks that writer's lane. An existence-only write is exempt, because it merges on its own.
- A restate seals the local device's rows and consumes captures of rows that other devices own.
- Restoring a late change to a row that the sealing device does not own records the decision and writes nothing.
- Every late change to an owner-bound row is the removed device's own. So the listing marks it as not restorable, and Settings offers only discard.
- Copied installations of one device share its id and so its rows. Their flushes merge as usual.

#### Key epochs

Each installation keeps a static X25519 device encryption key per vault. Desktop stores it in the credential store account `device-encryption-key:{vault_id}`, and Android in a sealed app-private file. The installation publishes the public half in a `device key` entry signed by its device key. The anchor sequences such an entry only for an enrolled device that is neither removed nor quarantined.

The anchor generates key epoch 1 when it sequences the first `recovery key` entry. In a space with a key epoch, a `key epoch` entry follows every later removal, recovery change, or kit `set role`. The anchor seals both in one transaction. A `key epoch` entry holds:

- A fresh random space key, sealed by HPKE to every live device with a published key and to the recovery key.
- The previous epoch key, wrapped with XChaCha20-Poly1305 under the new one.

A removed device receives no envelope, so it opens nothing sealed after its removal.

On the relay:

- Once the relay registers an epoch, a credential of an older epoch reads and writes no lane there, whatever epoch a record was sealed under.
- That credential gets only the next epoch's `key epoch` record, for 30 days unless the server sets another window. After the window, it gets nothing. [Relay access](../architecture/decisions/sync-encryption.md#relay-access) gives the reason.
- A kept device that lags opens its own envelope of that record in memory, authenticates at the next epoch, and reads on there. So it needs neither the delivered record nor the chain first.
- A key opened this way only reads. Until the selected chain yields that key, the device seals, pushes, and deposits nothing with it, and confirms no join with it.
- A device pushes no content while a removal is pending, or once a newer epoch committed. This also applies in a pass that was already running.

Removal in a space with a key epoch:

- A removal takes authority effect only once the stored set holds its `key epoch` at the next revision. Until then it is pending, which is neither a fork nor a freeze.
- The anchor that holds the current epoch key completes the removal.
- While a removal is pending, the anchor sequences only that `key epoch` and its own `device key`. So an anchor reached by handover before it published its key can still complete the removal.
- An anchor that cannot open the current epoch, through its own envelope or the recovery envelope, refuses to rotate. It never seals an epoch that nobody can open.
- Before any key epoch exists, a removal applies alone.

Plaintext epoch keys stay in memory only. Relay records and relay asset chunks are sealed with subkeys of an epoch key. A device opens them only with an epoch key from its own envelope. [Sync encryption](../architecture/decisions/sync-encryption.md#relay-formats) owns their formats.

#### Forks and cloned installations

A full-disk clone copies the writer key, so two machines can sign the same sequence. Two signed operations of one writer at one sequence are fork evidence when both conditions hold:

- Both signed headers decode.
- Neither claims an authorization revision below the shared operation before them. So a fork never freezes at a revision it cannot prove.

Every replica that receives the pair stores it without its bodies and forwards it. It keeps the writer's chain through the shared prefix and refuses anything past it.

- Every replica except the writer's own device excludes both branches, as [Sync merge rules](../algorithms/sync/README.md#authorization-and-exclusion) describe. A fork leaves no late changes.
- Each installation of the device keeps the branch it applied. A copy it only stored is excluded, as on other replicas. The installation rotates to a successor writer and re-seals the branch under it, so both histories survive.
- An installation destroyed before it re-seals loses its branch.

A device retires its own writer only on signed proof. Proof is either a stored evidence pair, or the operation at the hub's head of that writer, signed with the writer's key. That operation must lie past what the device stored or differ from its copy there.

- A claim with nothing signed behind it keeps the writer. Such claims are a forked entry, a higher stored sequence, a probe mismatch, or a fork refusal.
- On such a claim, the device treats the coordinator as away, so members still exchange, and reports `forkClaimUnproven`. Reason: otherwise a hub could burn the device's writers on its word alone.
- A re-seal that the old chain refuses fails before the device rotates, so it consumes no writer.

The anchor, and a member once the anchor confirmed storing a branch, keep nothing that the branch displaced. So its exclusion can leave the branch value with no version behind it. The anchor therefore re-seals, with its own writer, the current value of every live group that the stored branch wrote, as [displaced versions](../algorithms/sync/README.md#authorization-and-exclusion) describe. Every replica converges to the anchor's state, whether or not either installation ever re-seals, and the exclusion never reverts. Until that re-seal arrives or the row is edited again, two devices with the same operations can show different values of any register the branch wrote.

Owner-bound rows are the exception, because the anchor cannot seal another device's row. After a fork or handover exclusion, the anchor and members that released the displaced version keep the excluded value. The other replicas hold the displaced one. The difference lasts until the owner device writes the row again. That write is a later flush, its own re-seal, or a create after Reset sync state, which applies over a row with no version. A removed or destroyed owner never writes again, so the difference stays, limited to that device's own activity rows.

A fork of a writer of the anchor device freezes the anchor epoch at that writer's last authorization record below the fork. The anchor then re-seals only domain changes. Authorization continues only after a handover.

A compacted range is final. A replica refuses evidence of a fork at or below what it compacted of that writer, and keeps the compacted branch, because the branch bodies are gone. This refusal is a device-local integrity guard, not an authority rule. The replica admits the pair's authorization records first, because chain selection, epoch freezes, and writer retirement read only the stored envelope set.

Compaction lags per device, so two replicas with the same envelopes can differ on the domain fork for a while. The one that disagrees with the hub takes a fresh copy. It either cut below the hub's compacted vector or refused evidence of a branch the hub cut.

#### Founding, enrollment, and removal

The coordinator founds the space on its first pass with another enrolled device. The person key signs a charter that names the coordinator as anchor, with its device key, admin key, and recovery commitment. The anchor's device key and root secret live in the operating-system credential store and survive Reset sync state. So a new charter names the same device and admin keys.

- The pairing response carries the charter and the person public key over the pinned TLS session. The new device verifies and pins both. It installs that charter on its first pass and refuses any other.
- The anchor seals an `enroll` entry when it approves a pairing, before it replies. It seals a `remove` entry when a device is removed.
- Each pass also queues admin-signed proposals that repair a crash between pairing and sequencing:
  - An enroll proposal for each device that the selected log lacks.
  - A remove proposal for each enrolled device that this coordinator removed. A device that joined through an anchor server never pairs here, so a missing pairing membership is not a removal.
- When a pairing cannot present its charter, the coordinator keeps the approved membership and tells the device to pair again. The membership stays pending in the space until a pass enrolls it.
- Pairing the same device again needs a new invitation and approval, and reuses the membership. The membership is never rolled back, because a removed device id never enrolls again.
- Before the anchor seals each entry, it records the entry's revision and hash in the device-local writer record. Successor writers carry that high-water mark.

Proposals wait in a device-local outbox until the selected chain holds them or the anchor rejects them finally. The outbox holds at most 256 proposals, checks signatures on load, and removes duplicates by hash. The anchor sequences its own outbox on each pass. An admin device sends its proposals to the hub with `SyncPropose`, and the anchor's pass sequences them before it answers.

Removal cutoffs:

- A removal revokes the device's writers at the cutoff the entry records. The cutoff is what the anchor had stored of each writer, or nothing for a writer it never saw.
- Every replica except the removed device stores up to 1,024 operations per writer past the cutoff. It holds them as excluded and forwards them.
- It refuses later operations, except up to 1,024 more authorization entries right after them. These entries stay evidence for chain selection.
- A replica that stored later operations before it knew the removal drops them. A row loses its merge state with them only when no kept operation created it, so an honest row keeps its history.
- Of the writers a removal does not name, only the two per device with the lowest ids keep excluded operations past their genesis. Every replica stores the genesis of the other writers and the entries contiguous from it. So an honest operation that saw such a writer never waits for operations that no replica keeps.
- At the writer limits, a genesis the removal names, or an unnamed one with a lower id, displaces the stored unnamed writer with the highest id. So every replica keeps the same writers in any arrival order. An operation that saw a writer the limits refuse for good never waits for it.

An admin restores or discards each late change through a `resolve late` entry. [Sync merge rules](../algorithms/sync/README.md#authorization-and-exclusion) owns exclusion, displaced versions, and late changes. On top of those rules:

- Authorization entries that excluded operations carry still count for chain selection. So competing chains settle the same in any arrival order.
- A device that a newly selected chain no longer enrolls keeps its applied operations. Its new operations wait until a chain that enrolls it is selected again.
- A row whose every creating operation is excluded stays hidden until an operation creates it again. Honest changes to it are kept.

Re-sealing after exclusion:

- In an epoch that a handover opened, members may have released versions that an earlier anchor confirmed. So the anchor re-seals the current value of every live group that excluded operations wrote, as [displaced versions](../algorithms/sync/README.md#authorization-and-exclusion) describe.
- The anchor records each such restatement locally, so restoring a late change does not treat it as a newer edit. Only the anchor holds that record. So a restore by another admin may count the restatement as a newer edit and keep the anchor's value for that group instead of the late value.
- In the charter epoch no earlier anchor exists, and nothing is re-sealed.
- A replica that applied operations while it was the anchor released the versions they displaced. It records per writer the highest sequence it applied. When it later excludes those operations, even as a member, it re-seals and records the current value of every live group they wrote in the same way.

#### Anchor handover

An enrolled desktop sends its admin public key at pairing, so the coordinator can propose making it an admin.

An admin desktop can take the anchor after a complete exchange left it current with the coordinator. It seals a handover to itself, which opens the next epoch.

- The handover's old anchor vector is the per-writer maximum of the desktop's own stored vector and what the coordinator reported storing. It leaves out the writers of devices that this desktop quarantined.
- The new anchor refuses removals as `catching_up` until it knows every writer that vector names.
- An outbox keeps a proposal that the chain holds until a later epoch still holds it. So a proposal the old anchor sequenced after the new anchor's starting revision waits again and reaches the new anchor. The handover supersedes that sequencing.
- The anchor refuses, as final, a proposal that a later entry of its own abandoned branch reversed, whether or not that entry reached the new chain. Such entries are a role or removal of the same device, a recovery admin key, or a recovery key. So replaying one signed entry of a losing branch cannot restore what the branch itself undid. The rest of the outbox still reaches the new anchor.
- The coordinator keeps the hub, pairing, and first copies. So members keep dialing it and learn the anchor from the log.
- The coordinator holds the proposals it receives for the anchor in its outbox. The anchor collects them with `SyncForward` and reports final rejections in its next request.
- Members also reach a new anchor directly through [LAN peer exchange](#exchange), while the coordinator pin stays.
- A device that forked in an earlier epoch is not frozen when it becomes anchor.
- While a server anchors, the coordinator is one more device beside it. An admin desktop, the coordinator included, takes the anchor with what the server reported storing as the old anchor vector. It forces the handover when the server stopped answering.

A shared space changes owner through the same take. After an accepted ownership transfer, the owner's anchor sequences the admin role of the candidate desktop. That desktop then seals a handover to itself, which also names its person as owner. See [ownership transfer](security/collaboration.md#ownership-transfer).

#### Forced handover

When the anchor is lost, a forced handover needs no answer from it.

- An enrolled admin desktop seals a handover to itself with its admin key, frozen or not.
- An enrolled desktop that is not an admin derives the recovery admin key from a kit code in memory and seals the handover with it. Right after it, the desktop seals a recovery-signed `set role` that makes it an admin with its own admin key.
- The engine accepts a handover to a desktop that is not an admin only when the recovery key signed it. The new anchor must still be a live enrolled desktop, so a kit cannot make an unenrolled computer the anchor.
- A forced handover carries no old anchor vector. So entries that only the lost anchor sequenced lose to the new epoch, and their proposals return from outboxes.
- Only an enrolled device forces a handover. The coordinator keeps its own anchor path.
- The user can quarantine the lost anchor with the handover. This adds the old anchor to this installation's quarantine and proposes its removal to the new anchor.
- A kit forced handover continues from the highest ranked entry where the forcing desktop is still live. That entry may lie below a stolen anchor's removal or demotion of the desktop. The new anchor then removes the old one.
- When the log names a recovery encryption key other than the kit's, the new anchor first seals a kit-signed `recovery key` entry that names the kit's key. This entry comes before the removals. So a key that a stolen anchor planted receives no epoch past the one already pending.
- A recovery key made in Settings also stops opening later epochs after such an entry. The confirmation states this, and the user can make a recovery key again afterward.

Before it seals anything, a forced handover checks the entry it continues from. It is refused unless one of these is true there:

- The space has no key epoch yet.
- The log names this desktop's encryption key.
- For a kit handover, the log names the kit's recovery encryption key.

So a printed kit that a newer recovery key replaced cannot leave an anchor that opens no epoch. The user is told to use the newer code or to sync the desktop first.

The follow-up entries are the recovery key, the removals, and the promotion. The desktop queues them in the outbox, gated on the handover, before the handover seals. So a crash after the seal does not lose them, and a refused handover withdraws them. Each follow-up is sequenced on its own, so a rejected one does not stop the rest. A removal of a device already gone counts as done. The confirmation says when follow-ups still wait.

#### Handover authority and contests

Anchor handover follows one authority state that is computed from every stored entry before a chain is selected. Nothing read from the selected chain changes validity, enrollment, removal, holds, pins, or contests afterwards. So every replica selects the same head in any arrival order and under any writer ids.

Who may hand over and change roles:

- A handover is a take: its target signs it with the admin key it holds.
- Only the printed kit's key may hand the anchor to any live enrolled desktop or server. This key is the kit lineage key, and only a rotation it signs itself replaces it.
- An installed recovery key may do the same only while its installer is the anchor, or in the epoch its own handover opened.
- Only the anchor or the kit installs a recovery key. A recovery key never replaces the kit lineage key.
- Only the anchor's own key, the kit, or an admitted recovery key changes the anchor's admin role. So another admin cannot strip the anchor of its authority by naming a key it holds.
- A kit or recovery handover demotes every other admin to member. This disarms admins that a thief planted.

Contests follow the pure rules in [Sync merge rules](../algorithms/sync/README.md#authorization-and-exclusion). On top of those rules:

- An objection removes or demotes the take's signer or target.
- A single take without an objection stands even beside a writer fork of the old anchor. That fork's freeze is waived on the take's ancestry.
- A contest resolves when a contestant signs a `yield` (kind 5) that names the other handover. The anchor can withdraw its objection the same way. With crossed yields, the lowest hash wins.
- A kit handover pins its whole ancestry and wins every contest on it. A kit rotation that a leaked older kit contests is refused.
- When a writer fork of the anchor lies below a contest's freeze point, the freeze moves below the fork. Entries past that point and beside it take no effect, the anchor stops sequencing, and only a yield or the kit continues.
- A contestant seals its yield at its own branch head. The anchor seals its objection, a removal of the take's signer or target, or the withdrawal of one, at its own branch head.
- A writer with fork evidence, or a writer of a removed device, is retired. A successor that its device key certifies replaces it before it seals again.

Held devices:

- A device that any branch of a frozen epoch removes is held. Its row changes are stored, but neither applied nor dropped.
- A held device is served authorization records only, and no managed assets.
- Once the contest resolves, the removal cutoff of the winning branch decides its held changes.
- The hub answers a held device in full only about the device's own writers. About every other writer, state and push answers echo the value the device named, with no stability, foreign fork, or fresh copy offer. A refused push of such a writer's operation reads back the same way, with no refusal. A pull skips every such writer the hub compacted, whatever the device claimed. So the device is never asked for a fresh copy and cannot locate the compacted sequence. Hash lists and fork evidence of other writers come back empty, while evidence the device offers is still stored.
- Since those values are its own, a held device records no anchor marks.

Chain ranking and the record store:

- [Sync merge rules](../algorithms/sync/README.md#authorization-and-exclusion) define how chains are ranked.
- Authority reads only the record store: every authorization record, writer certificate, and fork twin a replica ever received, stored by content hash and never refused or deleted.
- A record counts only when its writer has a certificate naming the record's anchor device under the key that the device's enrollment names at the record's parent. A writer certified under any other key carries no authority, even under a key the old anchor holds.
- A device id is enrolled once for the life of the log, so its key never changes. A returning device enrolls under a new id.
- Two records of one writer at one sequence lower the freeze of each epoch instance that writer carries. The freeze moves to the writer's last record there below the fork. Its records past the fork count only as ancestors of records that other writers carry.

#### Known limits of anchor handover

- Any former admin or former anchor can force one freeze per kit cycle. This is a denial of service, never a takeover. A kit use disarms every key whose forks fall into its ancestry.
- A planted admin's take while the anchor is offline stands until the anchor returns and objects.
- Planted members stay enrolled, with no authority, until removed.
- The printed kit is the only key that rotates the kit, and the only tiebreaker. A lost kit cannot be rotated, so losing the paper loses kit recovery for good.
- A recovery key made in Settings recovers a lost single admin only when uncontested. It never settles a contest.
- A leaked kit can race its owner's rotation. On one anchor chain, the first `set role` that the anchor sequences wins, and every proposal of the other rotation is refused. On forked branches, the two rotations contest and neither moves the lineage. If the thief's rotation wins, the remedy is founding a new space.
- Removed and held devices are served authorization records, which carry the discovery keys in plaintext. So a held device can recognize the vault's LAN advertisements until a later rotation that it is not served. Its data sessions stay closed.
- Row changes that a replica applied before a contest became known stay applied until the contest resolves.
- A frozen contest blocks enrollment, removal, and role changes for the whole vault until a yield or the kit.
- Any holder of a once-valid admin key, a removed admin included, can enroll puppets on its own fabricated branches. This grows the record store without bound. Authority is not affected, since puppets contest by the ordinary rules and the kit resolves them. The kit cannot shrink the store, and only founding the space again reclaims storage.
- A planted live member, or an admin before its removal, keeps the normal exchange budget. It can push every replica to the storage backstop in about 45 minutes per connection. Recovery then needs the kit and a user action before data sync resumes. This is a denial of service with recovery, not a takeover.
- Junk can delay honest records but not reorder the classes below. Walk CPU grows with the store up to the backstop.
- A record that no check-valid chain from the charter reaches never raises the revision that operations wait for. Decoding refuses authorization revisions, log stamps, and writer sequences above the signed 64-bit range. So junk stays delay and backstop pressure and never stops selection.
- An attacker can plant refetch hashes that no peer can satisfy, at one pending envelope of transport each. The request list keeps asking for them with backoff. They count toward the backstop like pending junk.
- The key of the anchor at the local selected head can carry a kit record that continues from that head. An example is a puppet admin that a stolen anchor enrolled. It can do so once per kit proposal in total, outside the epoch instances that kit handovers opened. Opening more epochs by taking the anchor from itself does not raise this. So it can draw on the kit reserve that much. A record it sends at the head ahead of the honest one takes that slot from it.
- The selected head moves. So an honest kit record loses kit class once the head passes it, when it is neither an enrollment nor a handover, and lies outside an epoch instance a kit handover opened. It then travels in its sender's class, which only delays it.
- A writer can store two data operations at one sequence as fork evidence. Only its lowest such pair is kept from a batch. So pairs it seals at ever lower sequences grow the store only within the ingress budgets and the backstop.

#### Restored anchor

The anchor's writer record names the charter, epoch, revision, and entry hash of the last entry it reserved. Every sequencing step records the writer's committed sequence. The anchor compares the record with the selected head:

- A record one revision ahead is a rolled back seal, unless the writer lost part of its committed chain.
- A record further ahead, or in a later epoch, means the database was restored.
- A record of an earlier epoch is current, because a handover sealed elsewhere superseded what it sealed later.

A restored anchor, the coordinator or an enrolled desktop, acts as follows:

1. It moves to a successor writer before it seals anything. So no operation reuses a sequence of the entries that members still hold. It keeps that successor across restarts until it reserves an entry or loses its own chain.
2. It answers proposals `not_anchor`.
3. It waits up to ten minutes for members to push back the log. It does not wait without other enrolled devices. The wait counts from when its record first marked the restore, so restarts do not extend it.
4. It seals a handover to itself with no old anchor vector. So entries that only it had seen lose to the new epoch, and their proposals return from outboxes.

A log that holds only its charter cannot be continued. Content keeps syncing, and adding the devices again founds anew.

A database without a charter, beside a record that names a high-water mark, lost the log. A backup from before founding or Reset local data causes this. The coordinator then refuses to found a new charter over it. Restoring a database that holds the log, or Reset sync state, which drops the high-water mark, ends the refusal.

#### Recovery kit

A kit code derives two keys through distinct HKDF labels: the recovery admin key, and the recovery X25519 key that key epochs seal to. The seed is held zeroized and only in memory while a kit flow runs.

Rust holds kit code text in a type that wipes it on drop, in every kit flow. Copies in JavaScript strings, input elements, and Tauri IPC buffers are not wiped.

Creating and confirming the kit:

- A desktop vault that does not sync yet can create its kit from the devices panel. The seed waits in the credential store, and the vault database keeps the two public keys in `sync_recovery_kit`. The first enrollment founds the charter with them.
- Founding without a stored kit generates a seed, or reuses one that still waits.
- The seed stays in the credential store until the user confirms saving the kit by typing its last group. The comparison runs in constant time. The seed is then deleted.
- A later charter without stored keys gets a fresh kit. A kit that the log does not name yet cannot be confirmed on a synced vault.
- While the seed waits, its code and QR stay readable until the user confirms them.

Recovery key from Settings:

- Only the anchor desktop makes a recovery key. Other desktops tell the user that an admin computer must.
- A recovery key does not retire the printed kit. The kit keeps the lineage, and still forces a handover, enrolls, and settles a contest.
- The desktop proposes a `recovery key` entry that names the new encryption key before the `set role` that names the new admin key. So both rotations it starts, one for each entry, seal to the new key, and the replaced key opens no later epoch.
- A full outbox or a failed store changes nothing, because both proposals enter the outbox before the new seed is stored.
- A waiting key that the log names, or whose proposal still waits, is never overwritten.

Kit rotation:

- Replacing the printed kit is a kit rotation. It needs the kit code and works on any enrolled desktop.
- The old kit signs a `set role` that names the new kit's admin key, which moves the lineage. The new kit then signs the `recovery key` entry that names its encryption key. So racing rotations with copies of one code never pair one kit's admin key with another kit's encryption key.
- One key epoch between the two entries still seals to the old kit, which opened every earlier epoch. After the anchor sequences both entries, the old code signs nothing and opens no later epoch.

Using the kit on an enrolled desktop derives the key in memory and proposes making that desktop an admin. The desktop can then take the anchor.

#### Quarantine

Quarantine is a device-local list kept beside the outbox. It survives Reset sync state.

- Hub and client store nothing from writers of a quarantined device, and keep paging past them.
- A client remembers what its pulls turned away until the list changes.
- The listener refuses a quarantined device after the TLS handshake.
- A device never exchanges with a coordinator that it quarantined.
- When the list is unreadable, the device reports it, and the listener keeps the last list it read. So a damaged file never locks out every device.
- On an admin desktop, quarantining also proposes removing the device.
- Lifting the quarantine lets the operations arrive again. Quarantine never excludes anything.

#### People and capabilities

People are part of the authorization log in source. A release build shares Notes pages, projects, Chat channels, and Chat conversations, while Notes folders stay closed.

The charter founder owns the space and holds every capability, unknown bits included. Every other person holds the union of a direct grant and a grant that the anchor mirrors from the parent of an inheriting child space. So the broadest grant wins.

A live device of a person signs each person entry. The person must hold what the entry needs:

- Admitting a person needs `invite`.
- These need `manage_members`: admitting a person the log already names, changing or removing another person, and removing another person's device. A person the log already names is one a removal took away, or one with only an inherited grant.
- A person may always leave by removing their own direct grant.
- A grant never exceeds the signer's own bits or end date.
- `manage_space` comes only with `manage_members`.
- Nobody changes a person who holds more than they do.
- Nobody admits themselves or changes their own access. So an inherited or ending grant never becomes a lasting direct one.
- No entry names the owner. The owner's devices leave only by an admin removal.

#### Space ownership

Only the owner's devices hold an admin role and anchor. A transfer of a shared space is the exception:

- The anchor's own admin key offers an admin key that the log never named. It offers it to a device of a person whose direct Full access never ends.
- That device takes the anchor with a handover signed by the offered key, while no key rotation waits. This makes its person the owner from that revision.
- The offered key signs nothing else.
- An entry of the epoch that narrows, ends, or gives an end date to that person's direct grant objects to a concurrent take signed with the offered key. This works as a removal of its target does. So the take does not win by its higher epoch, and the epoch contests.

The transfer has these effects:

- It demotes the previous owner's other admin devices and retires their admin keys.
- It retires the previous kit and recovery keys. It vetoes every handover that the previous kit signs outside its ancestry, as a kit rotation does.
- It makes the offered key the kit and recovery key until the new owner rotates the kit to their own.
- It leaves the previous owner a direct Full access grant that never ends.
- It lists no cutoffs. So an operation of the previous owner's devices that claims an earlier revision is judged as the owner's. In a shared space, the owner holds nothing beyond Full access except the bits a build does not know. So a build that adds a capability cuts those writers at the transfer.

The personal space never transfers. The log, not the charter's founder field, names the owner. `sync_space_owners` keeps the owner from each revision. The judge of an operation reads the owner and the writer's capabilities as of the operation's authorization revision.

A private Chat channel moves its anchor between its admins instead:

- A candidate holds `manage_channels`, `invite`, `manage_members`, and `manage_space` from a current admin, with no end date. The project never bounds this grant.
- Every desktop in the channel offers its own admin key in its device key entry.
- A candidate's desktop takes the anchor with that key, without an offer from the anchor, in two cases:
  - The anchor sequences its promotion, because the owner named that admin on leaving.
  - The owner left the project, and the candidate is the first in key order with a desktop that offered a key.
- The relay admin set includes the offered keys, so the relay accepts the new anchor's records.
- The new anchor then repoints the project's bind at itself with a child anchor entry. See `docs/algorithms/sync/spaces.md`.

#### Person device entries

The device key that its certificate names signs a person device entry. The entry carries the device's DER TLS certificate, whose SHA-256 is the certified fingerprint. It also carries a P-256 signature by that certificate's key over the signed device certificate, under its own signature domain. Every replica verifies it. So a fingerprint enters the log only together with proof of its key.

- The log refuses, for its whole life, a device id, device key, or TLS fingerprint that it ever held.
- The anchor and every follower refuse a charter, an enrollment, or a person device entry unless the device id it names derives from the TLS fingerprint beside it. With the proof of the certificate's key, no person device entry can take another installation's id.
- A charter and an enrollment carry no such proof. So a space's owner can still name another installation's id and fingerprint there. See the [known limits](security/collaboration.md#anchor-and-authority).
- Pairing and member admission hold a peer's claimed id to the certificate it presents in the same way.

#### Joining shared and child spaces

The person's own devices join a shared space through the personal `device_enrollments` table. This applies whether the person founded the space under any parent, joined it by invitation, or is in it as a child of a shared space.

1. A device that holds the person key and is live in the space writes the space's charter and a person-signed certificate. It does this for each live device of the personal log that the space never named, or names without a published encryption key. A device that the founding enrolled receives the charter no other way.
2. The certified device installs the charter once a parent log it holds binds the space. Unless the space already names it, it writes back the `PersonDevice` proposal that it signs and proves.
3. A device live in the space places that proposal in its outbox for the anchor to sequence.

For a space the person joined, the certified device writes the proposal without installing the charter. Its join pass drives the person's joined record. Once the anchor sequences the enrollment, the device fetches the space's checkpoint from the anchor that the invitation named. It imports the checkpoint against the record's charter digest, as the accepting device did. A refusal or lapse there never ends the person's join on the device that holds it.

Checks on these requests:

- The anchor checks a device of the owner against its replica of the parent. In a space transferred from its founder, the new owner's anchor does not hold the parent. There the owner's personal log on the anchor vouches instead.
- Forwarding requires the device to be live in the personal log and in the space's parent log, with the certified device key and TLS fingerprint.
- Sequencing checks the parent log again. So a device that the personal log removed never joins, and a stale request or queued proof is dropped.
- A server enrolls the same way, since only issuing needs the person key.

A device live in a shared parent joins each child space that the parent's log binds, without an invitation. Holding the person key, it certifies and proves itself. It sends the child's `PersonDevice` proposal to the child's anchor over the parent's channel. That anchor sequences the proposal only when all of these hold:

- The device is live in the parent's selected log with the certified keys, fingerprint, and kind.
- No removal of the device waits for its key rotation.
- The certificate names the requesting device, and its device key signed the proposal.
- The person is a parent member.
- The parent's log binds the child under that charter.
- The child counts the person as a member. An inheriting child does so once it mirrors the parent. A restricted child does so only when it lists them.

Each refusal has its own code, and a replay is answered with the enrolling revision. The device then fetches the child's checkpoint from that anchor, which refuses a device that the parent removed or is removing. The device imports the checkpoint against the charter digest that the bind names, and confirms as an invited join does. Nothing is stored between steps, so each pass resumes from what the vault holds.

A device that does not reach that anchor on the LAN asks through the relay that the parent's log names:

- It seals the same proposal and its parent in a `ChildEnrollRequest` for the mailbox of the person whose device anchors the child. That is the parent's anchor, unless a member founded the child.
- The anchor desktop first applies the checks its listener applies over the parent's channel. It must anchor the child or the parent and may sequence. The device must be neither quarantined nor held by a frozen handover contest. The anchor then runs the same gate and sequences what passes.
- It uploads the child's checkpoint under a one-time relay grant only under three conditions. The child was founded under that parent, the parent has not removed the device, and both spaces name the same relay. It sends the locator, secret, digest, and size back in a sealed `ChildCheckpointGrant`.
- The anchor keeps the requests that a mailbox poll reads. It drops a request unless the sending device is a live member device of a parent it anchors. For a child it founded as a member, that parent is the child's parent. It serves the rest as one batch after the poll, so a request never delays the messages behind it.
- A refusal answers nothing.
- So that a replay gets no second grant, the anchor also drops a request in these cases:
  - It is dated outside the mailbox freshness window.
  - It is no newer than the last one served for that device and child, or within a minute of that one by the anchor's clock.
  - It is beyond a few per person in that minute.
- The device keeps only grants from the anchoring person it asked, made out to its own device key. It fetches the checkpoint once through the parent's relay and imports it against the bind's charter digest. It stays joining until the child's anchor confirms it, directly or with a signed log head through the relay.
- Requests and grants live in memory, so the device asks again for a lost step after the growing wait.
- The relay path needs the requester to be a contact of the anchoring person, and a desktop anchor. It runs only for a space that names a relay.

A space whose sharer has no relay moves changes between people only over direct links to its anchor.

A device enrolled with the parent's anchor asks it for nothing. A device without the person key cannot certify itself. Both reach a child through the personal enrollment rows, once another device of their person that holds the key is live there. This covers the founder's devices that the founding enrolled and those enrolled after it.

#### Removing people and devices

- When the personal log removes a device, the anchor of each shared space of the owner, as an owner device, sequences that device's removal there.
- The anchor of a child removes there any device, of any person, that its parent removed.
- In a space that another person owns, a live device of the member proposes a `PersonDeviceRemove` for each device that their personal log removed.
- Removing a person's last grant removes every device of theirs in one entry, with merged cutoffs and a rotated discovery key, like a device removal.
- Mirrored grants carry no end date, so a parent removal ends them through the next mirror.
- The anchor of a child also ends the direct grant there of a person that its parent removed. So admitting the person to the parent again restores only what the child inherits.
- One mirror pass sequences a bounded batch, removals first, and the next pass continues.

Only the anchor reads the clock. It ends a direct grant whose end date passed with an ordinary person removal. So a replica with a wrong clock changes nothing.

The engine also lets the anchor remove a person admitted directly who enrolled no device by a deadline, as [Joining](security/collaboration.md#joining) describes. The anchor's pass does not run this removal yet. So an accepted invitation that never joins keeps its grant until a member removes it.

The anchor desktop or server runs the mirror and the end date removal on every sync pass of each space it anchors and may sequence. This includes a desktop that does not coordinate. Each pass runs a bounded number of mirror rounds and uses a fresh random discovery key for each entry.

#### Closing, adopting, and leaving spaces

Stop sharing ends a shared space on its anchor:

1. The anchor removes every person other than the owner, and waits for each removal's key epoch.
2. It sequences a space close, signed by a device of a person who holds `manage_space`. The engine accepts the close only once the owner is the only person left.

After a closure, every entry is refused as `space_closed`. The closed space keeps its rows with the owner, seals and applies nothing, and exchanges authorization records only. This is the same as a space that a superseded bind closed. Content is never merged back into the personal space.

A space parent entry makes a top-level shared space the child of another shared space, once. A device of a person who holds `manage_space` signs it.

- The anchor sequences the entry only when three things hold. It holds the parent's log, the parent has the same owner and is open, and the parent does not descend from the space.
- With `inherit`, the anchor mirrors the parent's people in the pass that sequences the entry. The space's own direct grants stay.
- Followers cannot check the parent, and the parent can change hands or close later. So the anchor repeats those checks on every mirror pass, and mirrors nobody from a parent that fails them. This removes every inherited grant and never mirrors the parent's new owner.
- The entry changes whose people the space follows. Its rows and the bind that roots it stay where they are.

A device live in the parent enrolls in a space adopted into it through the same child enrollment:

- It asks the parent's anchor over the LAN, at most every ten minutes, which open spaces that anchor holds adopted into the parent.
- The anchor gates the proposal on the space's own sequenced space parent entry and on the charter it installed, instead of on a bind.
- The device keeps the last list between asks. So a space that the anchor was not ready to admit retries on its own wait.
- The device purges an imported space whose own log links it to neither the charter's parent nor that parent again.
- The anchor of an adopted space removes there any device that the parent its charter names removed. It also removes any device that the parent its entry names removed, when the device's person holds no direct grant in the space. So a guest of the earlier share who is also a project member keeps their own grant when the project removes them. The next mirror ends only what they inherited.
- The anchor serves its checkpoint to no device that either parent lets go by those rules. It sequences a device of the owner only when both parents vouch for it.
- Asking for adopted spaces through the relay is planned.

A device that a space's selected chain removed discards its pending captures of rows homed there. So those captures stop blocking seals and idle detection.

A device purges a shared space when it leaves the space, or when a child space's log removed it while it stays in the parent. The purge runs in one transaction with capture off and deletes:

- Every row that `sync_rows` homes in the space, from its domain table, with its owned rows.
- The merge state and local bookkeeping of those rows.
- The space's `sync_spaces` row with its log, writers, keys, scopes, and binds.

The purge writes no operation. So the remaining members keep every row and see the leave only as the person removal in the log.

- Leaving a parent first purges every space recorded under it, deepest first. A child that an open join of its own names is kept, and it keeps the parent too.
- The device never purges the personal space, a space it anchors, or a space that still parents another.
- When a foreign key ties a row of another space to a purged row, the purge fails and keeps the space whole.
- Files outside the database, such as a project's working folder, stay.

#### Write rules

Write rules are enforced in source. Every replica judges each change of an operation after readiness and before merging. It judges the change against two things, both read only from the log:

- The manifest's write rule for the change's table.
- The capabilities that the writer's person held at the operation's authorization revision.

A change that the rule refuses holds the operation invalid, which blocks that writer's lane. So every honest replica converges without it. A writer's person is the person its device enrolled under, identified by the contact id of the person key.

A write rule names these:

- The capability its table needs. A table without one is owner only.
- Whether only the space's root row needs it, apart from the groups that the rule leaves open at the root. So an editor renames, restyles, and edits inside a shared Notes page or folder, which stamps its edit time. Moving, archiving, trashing, or deleting the root needs `manage_space`.
- A decision, which writes only the decided state of a row that someone else created with its own capability. It names its decider, or no one, in its decision columns. A create records no decision. For example, a Notes suggestion is accepted or rejected only with `edit_notes`.
- Whether rows are append only.
- An author column. A create must set it to the writer's person, and only the row's creator changes the row afterward. Another person may delete the row only with `manage_space`, or, on a table with a deletion capability, only with that capability.
- A deletion capability. A tombstone needs it besides the write capability, and so does a write that records the removal of a row whose key derives from its content. It applies to tables whose rows other people's rows cascade from: `manage_space` on Notes comment threads and comments, and `manage_channels` on Chat reply threads, items, and messages. So a commenter never deletes another person's reply with them. Manifest validation refuses a commented cascade parent without one.
- An editor column. A write may only set it to the writer's person or clear it. It grants no ownership.
- Reference columns that must name a row of the operation's space. A row counts as inside in two cases. The same operation creates it while no replica records it yet, or a share restates it into the space. Otherwise a recorded row keeps its home, whatever an operation carries for it.
- Reference columns that may instead name a row of an ancestor space, never of a child, sibling, or unrelated space. So a link in a private channel or direct message reaches its project's channels, and never the reverse.
- Columns that stay empty in a shared space, because they hold one person's values. Every change sealed into a shared space, and every restatement, carries those columns empty. So sharing a scope clears them on the sharer's devices. A received non-empty value is refused.

A scope rule may also keep a row personal by an immutable column value, under any parent. For example, an external working folder stays personal under a shared project.

Creators and creator-bound tables:

- The creator is fixed at creation. It is the author value of an immutable group, or else the person behind the writer of the row's first immutable group. So every replica judges ownership alike in any arrival order.
- The manifest marks some tables creator bound: Notes comment threads, comments, and suggestions; Chat conversation items, messages, revisions, mention references, and their targets; and Projects task history.
- A creator-bound table keys each row as `{prefix}:{tag}:{unique}`. The tag is a hash of the creating person's contact id.
- In a shared space, a Create of such a row passes only from a writer of the person its key names. So a forged Create of another person's row is held, whatever context or clock it claims.
- A restatement is a Create too. So a share carries only the creator-bound rows of its sharer's person.
- A late create of another person's creator-bound row is refused at restore, instead of being sealed into a lane every peer holds.
- Manifest validation requires a key-parent child of a creator-bound table to be creator bound.
- A participant id that is not a contact id, such as an agent's, names no person. So no member writes a row in an agent's name in a shared space.

Cascading deletions:

- A tombstone that an author or editor rule refuses passes only when it follows the deletion of a real parent. The parent is a key parent or an immutable cascading parent. A tombstone that the operation saw must delete that parent. Otherwise, a tombstone that the rules allow this writer must delete it, in the same operation or a later one of its chain.
- The cause that a tombstone names proves nothing, since the writer chooses it.
- A receiver waits before judging until it stored the writer's later operations up to its cutoff, the end of the chain, or 512 operations (two chains). So every replica judges a cascade split across chains alike.
- A parent tombstone more than 512 operations later counts as no parent, and the operation is held.
- A seal also drops every change that depends on a denied one.

The owner is exempt from the rules in the personal space, whose rows predate contact ids. An unknown capability bit grants nothing to anyone but the owner.

At seal, the same judgment runs over local changes at the sealing revision. A denied change is not sealed, its capture is consumed, and the seal report counts it. A denied edit recovery entry lists the row, and the row's domain value keeps the edit on this device only.

#### Narrowing cutoffs

Narrowing uses cutoffs. These events each list a cutoff per writer of the person's devices, as a removal does:

- A person access change that drops any capability.
- An end date passing.
- A removal that leaves another grant standing.
- A mirrored narrowing.

Every operation past the cutoff becomes a late change. Someone who still holds the capability restores or discards it.

- Each enrolled device has a floor: its enrollment revision, raised to the latest narrowing of its person.
- A writer whose Changes operation claims a revision below its floor is cut before that operation. So stamping an old revision gains nothing. Operations before a cutoff keep being judged at their revision.
- A cutoff can fall inside a run of operations that continue one another. It then moves before every deletion of that run that follows another row's deletion and whose judgment would read an operation past the cutoff. So a cascade split across the cutoff becomes late changes whole on every replica, whether the cutoff arrived before or after it. Other operations of the run before the cutoff still apply.
- A floor never cuts an operation held for a newer format or manifest, since only a build that reads it may judge it.
- The narrowed device itself keeps every own operation past its cutoff, beyond the 1,024 that other replicas keep. So each of its edits stays recoverable as a late change.
- The device continues with a fresh writer, admitted after the narrowing. Every operation of that writer is judged at the new level.
- A writer that the anchor had not stored when it sequenced the narrowing is cut only once it claims a revision below the floor.
- Edits that an honest device sealed offline before it learned of the narrowing also become late changes.
- A widening needs no cutoff.

#### Authorization log entries

Operation kind `3` is an authorization log entry for the [anchored authority](#topology-and-authority). It holds an admin-signed proposal plus what the anchor adds when it orders the proposal. Proposals are enroll, remove, set role, resolve late rows, and handover. Entries chain by entry hash from a space charter that the person key signs.

- The signed header carries the entry hash and the revision before the entry. So the body may hold a handover's full version vector.
- Entry kinds that the build does not know round trip unchanged.
- The contracts also define writer certificates, which a device key vouches for instead of the person key, and recovery kit codes, which derive the recovery admin key.
- The contracts define person and space entries: admit, access, remove, person device, person device remove, space parent, and space close. The proposing device signs them. A person device entry carries a person-signed device certificate. Unknown bits of capability masks in these entries grant nothing.
- Every replica verifies and applies the chain.

### Exchange

The coordinator desktop is the main hub. Sync requests, including content-addressed asset transfers, share the mutual TLS listener of the LAN sync protocol, with one request and one response per connection. Every request names a space and the device. The listener authenticates the device as an enrolled peer first. The hub answers only after it checks that the selected log of that space enrolls the device (see [space handshake](#space-handshake)).

Spaces and charters:

- The personal space id derives from the vault id.
- A space charter names its founder's person key and whether the space is personal or shared. A shared charter also names its parent space and scope root.
- A shared space id derives from every charter field except the anchor admin key. That key is the founder's admin key derived from the space id, and the founder's signature and the parent's bind still commit to it.
- A device installs a shared charter only when the parent's log binds its digest, so it refuses another charter that a holder of the person key signs for the same id.

The engine stores the home space of every row and holds shared spaces. The manifest declares the home space of each row (see [home spaces](../algorithms/sync/README.md#home-spaces)). A person founds a shared space by sharing a Notes page, project, Chat channel, or Chat conversation. This is implemented in source, with physical two-person acceptance pending. The long poll and the planned member exchange of a pass, with LAN discovery, run in the personal space only. A shared space exchanges with the coordinator, the anchor server, and the desktops that anchor it, and through its relay (see [space handshake](#space-handshake)).

#### Authorization record exchange

Before the operation lanes, every session exchanges authorization records in pages with `SyncRecords`, `SyncRecordGet`, and `SyncRecordPush`.

- The session runs with every paired peer. Removed, held, and not yet enrolled devices get these records and nothing else. Quarantined devices get nothing.
- A page serves, in order: kit records, yields and objections, ancestors and certificates the peer named as missing, records of live devices, and the rest. Each page keeps a share for the rest.
- A writer belongs to a live device only when its certificate names a device live and not held at the local selected head, with the device key that chain enrolls for it. Any other key leaves the writer in the rest.

A record that the kit key signs takes kit class only when its carrier writer's certificate names the device key fixed by the signed content or the local selected chain:

- For an enrollment: the key it enrolls.
- For a handover: the key of its target.
- For any other kit record: the key of the anchor at its parent, when that parent is the local selected head or lies inside an epoch instance a kit handover opened.

Otherwise the record travels in its sender's class, which only delays it.

Each kit record spends three slots: its entry, its parent and proposal pair, and its proposal. Each slot takes one entry. The proposal slot exists once per epoch instance a kit handover opened, and once in total outside them. The replica derives slots from every verified stored record, node or not, so a spent slot stays spent. The slot outside those instances goes to the first stored record that binds there, else to the first one a batch sends, so a rewrap at an older parent cannot take it from a record at the head that arrived first.

An envelope that is neither a record nor a certificate is kept only when it is one of these:

- A fork twin of a verified stored envelope at the same writer and sequence.
- One of two envelopes of one batch that both verify under the writer's certified key. Only the writer's lowest such pair counts, and only below every pair the store holds for that writer.
- The envelope such a pair continues from.

A store keeps the two halves of each pair next to each other, so a page splits at most one pair. A replica keeps the data envelopes a page left unpaired, up to twice the largest operation. It takes them in again with the next page from the same peer on the same stream (pulled, requested, or pushed), charged to that peer's budget again. An empty push admits nothing. Purging a pending twin also purges the evidence kept beside it.

Missing parents and certificates:

- A replica keeps asking every peer for the parents and certificates its stored records reference.
- Backoff doubles per peer, up to an hour. A new or reconnected peer resets it for itself only. Keys in backoff do not count toward the 256 keys of one request.
- Requests to each peer rotate through the wanted keys and refetch hashes. Each request resumes after the last key the peer answered, so every key is asked within as many answered requests as there are wanted keys.
- When the keys do not fit one request, two kinds fill up to half of it first: ancestors of kit records that took kit class, and of yields whose signer is an admin at their parent and at the local selected head.

An envelope whose writer has no stored certificate waits pending. When the certificate arrives, the replica deletes a pending copy that does not verify and keeps its hash on the request list until a verified copy is stored. Reason: the envelope hash leaves out the signature, so an honest copy that arrived while the bad one was held was dropped.

#### Record budgets and storage backstop

Each peer has a record budget per 10 seconds:

| Peer | Bytes | Envelopes |
| --- | --- | --- |
| Removed, held, or not live at the local head | 64 KiB | 64 |
| Live | 8 MiB | 2,048 |

- Windows, cursors, and backoff count per space and device id, because a device id is a claim that another person can enroll in a space of theirs.
- A page that starts within the budget is taken whole. Later windows repay its overspend.
- No preference raises the backstop bound or lowers the low budget below its floor of 16 KiB and 16 envelopes.

The storage backstop:

- It stops the operation lanes once records take 2 GiB or 2,097,152 envelopes, or free disk space falls below 512 MiB.
- Records of the first three page classes keep arriving from a 256 MiB reserve. 64 MiB of it is only for kit records and the ancestors and certificates they reach.
- Everything stops below 128 MiB free, or once a kit record no longer fits the reserve.
- Every limit restarts when the vault changes.
- Settings shows the stop with a resume action. It alerts when one device's records pass 64 MiB, all records pass 1 GiB, or a writer has two verified certificates or a verified fork.
- A device is charged only for writers whose verified certificate names it with the key the local selected chain enrolls for it. Other writers count only in the total, and a fork of such a writer names no device.

Status: the backstop bounds, alerts, backoff, request rotation, and kept unpaired data envelopes are device-local and reset on restart. Linux and Android read free space on the vault volume. Other platforms, Windows included, apply only the byte and envelope bounds.

The operation lane of a held device stops at its first row change, because a chain admits no gap. Its later authorization records spread through these pages alone. A record that changes the store applies in the same pass even when no operation arrived, so its holds take effect.

#### Records on a relay

A relay carries the same records in one sealed lane per space.

- Only the anchor fills the lane, from its own store. It does so only while its log is open and not frozen, no removal waits for its key, and the log's key epoch is the newest key the device opened.
- Every member admits the lane's envelopes as a page from a peer, with the same budgets and backstop. The relay's arrival order selects nothing, and a forged or out-of-chain record is refused as on a direct link.
- The lane is never trimmed. It holds at most 16 MiB and 65,536 records per space, on the server and in what a member reads of it.

Because the lane is never trimmed, the anchor uploads only verified envelopes, the selected chain and its certificates first. Each other kind goes only while it and the less needed kinds hold at most a share of the lane: half for contest records, three eighths for fork evidence, and one eighth for the rest. What the anchor does not upload travels over direct links.

A member reads the lane again from its start when the lane lost records, when a new key may open skipped ones, or when its store wants a record. Each reread waits longer, up to an hour. The bound covers everything it receives between two rereads.

#### Member exchange

Members also exchange with each other over the LAN.

- Every enrolled member desktop runs a sync listener on the coordinator port while sync runs in the active vault. It stops when sync stops or the desktop starts coordinating.
- An enrolled phone runs the listener only while the app is in the foreground. The app pass starts it after the frontend reports the app visible. Hiding the app stops it before the report returns.
- A phone listener binds IPv4 only and reports only the source address of its default route. It never advertises and never answers `SyncPropose`, because a phone never anchors. WorkManager background passes only dial.
- A member listener serves only sync requests and, on a desktop, vault copies (see [Bootstrap, assets, backup, and compaction](#bootstrap-assets-backup-and-compaction)). It refuses pairing, other enrollment, and contact requests with a typed code.
- Only the listener of the anchor that the selected log of the named space names answers `SyncPropose`. No member listener answers `SyncForward`.

Pairing stays with the coordinator, because the pairing connection also serves the first copy. The coordinator proposes the `enroll`, and the anchor sequences it like any proposal.

Only the anchor settles a proposal. A sequencing appears as a signed log entry. A final rejection is unsigned. A device trusts it only from a connection pinned to the anchor's enrollment, or from a coordinator that handed the anchor over. That coordinator relays only rejections that the anchor named by the log reported.

Admission:

- Mutual TLS accepts exactly the certificate fingerprints of devices that the local selected authorization log enrolled and this installation did not quarantine.
- Removed devices are included, because they still need the records that settle their branch. A removed device gets record exchange only.
- In a shared space, a device that a pending removal names also gets record exchange only, until its key rotation completes.
- A held device keeps its sync session but receives no snapshot copy, person key, or managed asset.
- The handshake may use an admission read up to 5 seconds old, so connections that never authenticate cannot force a log read each. Every authenticated connection is checked again against a fresh read.
- Every refusal is typed and logged without keys or certificates.

The peer book holds member endpoints:

- `SyncHello` carries the endpoints the sender listens on. `SyncState` reports up to 32 member endpoints with their device and observation time.
- Each device keeps them in a bounded device-local peer book under its app config directory, validated on read and pruned to the live members of the log. The device writes the book atomically, and only when its content changes. A damaged book starts over, because it only holds address hints.
- A reported observation time is clamped to its arrival time. On eviction, endpoints a member announced in its own hello outrank reported ones, so no member can push real endpoints out with future times.

A pass exchanges with other members after its coordinator exchange, or when the coordinator is unreachable:

- At most three member exchanges run at once on a desktop and two on a phone, not counting the coordinator.
- Order: the anchor first while it is reachable and is not the coordinator, then members found on the LAN, then the newest peer book endpoints.
- The device dials each member pinned to the certificate its enrollment recorded.
- A failed coordinator exchange, also while moving managed assets, still lets the pass exchange with members.
- Pages follow arrival order, so the anchor's authorization entries reach a peer before the geneses they enroll.
- What a member refuses, such as an operation of a writer it does not know yet, is retried on the next pass and never becomes this device's status.

The long poll goes to the coordinator. While the coordinator is away, it goes to a non-coordinator anchor that answered a complete exchange in the same pass, held at most for the fallback interval.

LAN discovery runs on desktops only:

- A member desktop advertises its listener over DNS-SD while the listener runs, under its own hourly member tag with the current discovery key only.
- Before planning, a desktop browses for the tags of the live members' enrolled certificates, under the current and the replaced key. It browses at most once a minute, for at most 3 seconds, and keeps results in memory for 10 minutes.
- A phone neither advertises nor browses for members.

After a handover the log names the new anchor:

- Each device keeps a device-local anchor pin, separate from the coordinator pin, with the anchor's device id and the certificate fingerprint its enrollment recorded.
- Every pass rewrites the pin from the selected log, which always wins. The pin stands in only while the log cannot be read.
- The pass dials the anchor through the peer book, pinned to that fingerprint. It does not pair again or change the coordinator pin or its generation.
- What the anchor reports storing in that exchange records anchor marks, so displaced versions it holds are released.
- Once the anchor answered, the pass sends waiting proposals to it directly instead of to the coordinator, also while the coordinator is away.
- A member listener relays the geneses of other members it stores. The receiving engine admits them only for devices the log enrolled.

#### Requests

| Request | Response | Purpose |
| --- | --- | --- |
| `SyncHello` | `SyncState` | Compare stored version vectors; a probe of the device's own head finds a clone whose chain has the same length as the hub's |
| `SyncPush` | `SyncPushResult` | Upload operations the hub lacks, stored up to the first refusal |
| `SyncPull` | `SyncOps` | Download operations the device lacks, in per-writer order |
| `SyncWait` | `SyncState` | Long poll that returns when the hub stores more, when a newer wait from the same device arrives, or before the control timeout |
| `SyncHashes` | `SyncHashList` | Consecutive operation hashes of one writer, to locate a fork point |
| `SyncForkEvidence` | `SyncForkPair` | Offer up to two operations of a forked writer and receive the fork evidence the hub stores; `SyncState` lists each forked writer with its fork sequence |
| `SyncWriterHead` | `SyncWriterHeadOp` | The signed operation at the hub's stored head of one writer, which the writer's device checks before it takes a claimed fork as proven |
| `SyncAssetQuery` | `SyncAssetPresence` | Which referenced files, by class, digest, type, and size, the hub holds |
| `SyncAssetPut` | `SyncAssetReceived` | Upload one chunk of a file the hub lacks; the answer says where the next chunk starts |
| `SyncAssetGet` | `SyncAssetChunk` | Download one chunk of a file the hub holds |
| `SyncPropose` | `SyncProposed` | Send one admin-signed authorization proposal to the anchor and receive the revision that sequenced it or a rejection code |
| `SyncForward` | `SyncForwarded` | On an anchor that is not the hub, report up to 32 final rejections and collect up to 32 proposals the hub holds for it |
| `SyncSpaces` | `SyncSpaceList` | Name the spaces the sender believes both devices are enrolled in, each with its head digest, and learn which of them the hub answers |
| `ChatLiveRead` | `ChatLive` | One page of the live execution of a work assignment the answering desktop executes, read by an enrolled phone; see below |
| `ChatApprovalResolve` | `ChatApprovalResolved` | An enrolled phone's answer to an approval open on work the answering desktop executes; see below |

#### Operation transfer

- Operations travel as base64url pages that fit the 1 MiB control frame. A page always holds at least one operation of the maximum size.
- Building a page reads the pending operations of each writer in small chunks. A page thus never reads the whole log, even for a peer that knows nothing.
- One exchange moves a bounded amount of operations in each direction. The device applies what it pulled before the next exchange continues, so a long backlog never waits unapplied in full.
- Push refusals are `gap`, `fork`, `revoked`, `invalid`, `unknown_writer`, `newer_format`, and `writer_limit`.
- The hub accepts a writer's genesis only from the device its certificate names, and other operations only for writers whose genesis it holds.
- The hub only stores and serves. Its own sync service applies what it stored, so apply runs in one code path on every device.
- An operation is acknowledged only after it is committed. A hub receipt means delivery, not that another device applied it.
- An operation from a newer format or manifest, or one that fails intrinsic validation, is stored, forwarded, and held, with its reason visible in status. Everything causally after it waits.
- The first service pass of each space after the app starts classifies operations held for a newer format or manifest again. An update thus releases what the new build reads, and the writer's lane resumes.

#### Stability

The coordinator's service pass recomputes stability: the operations every counted device holds. Every `SyncState` reports it as `stable`, never beyond what the hub stores. Clients keep the last `stable` vector they received.

- Counted devices are the anchor and every other device the selected authorization log enrolls, has not removed, and does not find dormant.
- A device's enrollment time is the stored time of the entry that enrolled it.
- A device acknowledges the context of the newest operation with a known context of its newest active writer. A device without an active writer acknowledges nothing and holds stability at nothing.
- A device is dormant when the coordinator's clock is more than 90 days past the newest receipt of any of its writers' operations, or past its enrollment time when it has no operations. Receipt time is used so a skewed device clock cannot make others dormant.
- A device whose enrollment time is unknown is neither counted nor dormant, and Data settings asks to add it again.
- Dormancy and stability are derived on every pass and never stored, so a returning device counts again at once.

#### Compaction

Only the personal space is compacted. A shared space keeps every operation body, because a person who joins starts from its full signed history, and its counted devices name only those already enrolled. Its log grows until checkpoints can start from a compacted history.

- Compaction runs at the end of a service pass, in batches of 256 operations within 200 ms, each committed on its own.
- It first hydrates every row version that still refers to an elided body. It then empties the bodies of applied change and acknowledgement operations at or below the stable vector, and keeps their headers.
- It never compacts a writer's head, genesis, or revocation. It compacts a device's own active writer only up to the head the hub last confirmed, and a forked writer only through its cutoff.

A peer whose knowledge is behind what the hub compacted receives `bootstrap_required` in `SyncState` and in pull refusals:

- A fork pushed inside the compacted range gets the same answer.
- The peer still pushes its own operations, but pulls nothing until it receives a fresh copy of the vault.
- A replica raises the same state itself when it refuses the evidence of a fork the hub reports, or when it compacted operations the hub cut. Its unsent operations wait for the copy.
- Data settings explains the state and offers the fresh copy as one confirmed action, never started automatically.
- The copy is a bootstrap. It seals pending captures, carries forward every operation the snapshot lacks, and keeps a rollback copy. It keeps this installation's writer when its high-water check passes.

#### Managed assets in exchange

Managed assets travel as files beside the operations that reference them. Each domain declares its asset classes in the manifest. A class fixes the vault directory of its files and their byte bound, at most 64 MiB. Music declares its class before any of its tables replicate.

| Class | Bound | Content check |
| --- | --- | --- |
| Quick note images | 25 MiB | Supported image of the referenced type |
| Quick note recordings | 24 MiB | WebM, Ogg, or MP4 audio container of its type |
| Music artwork | 10 MiB | Supported image of the referenced type |
| Profile pictures, project images, Notes page icons | 3 MiB | Supported image of the referenced type |
| Notes page covers | 8 MiB | Supported image of the referenced type |
| Notes files | 50 MiB | A previewable content type must carry its signature |
| Chat attachments | 50 MiB | Supported image or UTF-8 text of its type |

Receiving rules:

- A wire asset names its class. Before it creates a file, a receiver refuses an unregistered class or a size above the class bound. The hub also refuses an upload for a domain that replicas cannot write.
- Chunks stream into a temporary file beside the target, one chunk in memory at a time. The file moves into place only when the digest, size, and class check pass. A refused or abandoned transfer removes it.
- A stopped process can leave temporary files. They are removed when the asset store next opens or an anchor server starts, once they are older than any transfer could still be writing.
- An anchor server checks digest and size only. The receiving clients run the class checks, again before they commit the file. Reason: an anchor renders nothing, and keeping image parsing out of an Internet-facing process is worth more than refusing early.

Transfer rules:

- A client uploads the referenced assets the hub lacks before it pushes, so a peer that pulls a reference finds the file. It downloads the assets it lacks after applying.
- Chunks fit the control frame, and each direction moves a bounded number of bytes per pass. An interrupted upload resumes from the offset the hub reports.
- A note can arrive before its images. A file the hub does not hold yet is asked for again after the next pull that brings operations, or after a short delay.
- Presence is checked by file type and size, so a damaged file of the right size is not fetched again until it is replaced locally. Verified bytes that arrive for it replace it.
- A presence answer does not renew a file's cleanup grace, so a peer cannot keep an unreferenced file alive by asking about it.
- A held device gets no presence answer, chunk, or upload. Its client skips the asset pass without reporting a problem until the hold ends.

#### When clients exchange

- Clients exchange after debounced commits, on start, on Android resume, on Sync now, and on a fallback interval. They keep a long poll open while enrolled.
- Failures back off up to five minutes. Changes queue locally while the hub is unreachable.
- Outside the foreground, Android exchanges through WorkManager: a 15 minute periodic pass while enrolled, a one-time pass when the default network or its addresses change while the process runs, and a one-time pass when the app leaves the foreground with changes waiting. Work that waits for a network constraint covers network changes after the process ends.

#### Version refusals and update status

- A relay that refuses this app's protocol version is left alone for 30 minutes by passes, relay naming, and the mailbox poll, unless the settings name another relay. A repeated request cannot change the answer. Each relay problem is logged once until it changes.
- A version refusal on any path names the older side. Paths are other devices, the anchor, the relay, and a listener that answers an older dialer.
- Sync status keeps one Rust-owned projection of who needs an update. It adds held operations, mailbox messages waiting for an update, and proposals waiting for an anchor update.
- Sync shows this projection in place of a bare offline, and the sync button carries a warning. When this device is the older side, the updates button checks for a release.
- Own vault exchanges also carry each side's app version and platform. Shared spaces never carry them. An own relay or anchor server reports its release version once authenticated; a development server reports none.
- Each device keeps the last version it saw per live enrolled device and server, with the time seen, in a versioned device-local file.
- The updates panel lists those that run an older version than the newest one this device knows, each with steps to update it. The newest version is this device's own or the release the updater found. A device on a stable release is measured only against stable versions.
- A refused side stays in the sync section. A newer peer counts as this device needing an update.

#### Chat live reads and approvals

`ChatLiveRead` is the one read of application data outside replication, and `ChatApprovalResolve` is the one write. Both travel only on the LAN, over the coordinator or member listener of the executing desktop, never through a relay or anchor server.

Chat execution timelines stay on the device that runs the work. A phone with a reply thread open pulls the newest run of each recent work assignment of that thread from the executing desktop, finished runs included.

- The desktop admits each read against a fresh read of the selected log and its own quarantine, and fails closed.
- It answers only work it executes. Other work gets `chat_live_not_here`.
- It returns an allowlisted page of at most 600 KiB from the run's turn after the reader's change cursor.
- A read may wait up to 12 seconds for the next change, one wait per device and assignment. The device is admitted again before a waited answer is sent.
- It never serves approval requests, secrets, provider and environment data, folders, or changed files.
- Off the LAN, the phone shows the synced work row, and the reply arrives by replication.

`ChatApprovalResolve` answers an approval the phone sees in the replicated approval reply. That reply carries the request id, offered decisions, and concrete subject, without the folder it runs in.

- The request names the work assignment, the approval request, a command id, and one decision: Allow once, Deny, or Cancel turn, with the provider option the reply offered.
- The protocol refuses session grants and edited tool input.
- The desktop admits the request like a live read and answers only work it executes. It finds the request open on the newest run of that assignment and resolves it through its own approval path, so its access checks and stale and duplicate rejection apply.
- `chat_approval_stale` means the request is no longer open there.
- `chat_approval_refused` means those checks refused the answer. The person then gives the answer on the desktop.

#### Space handshake

Every `Sync*` request names one space by id. A listener holds one enrollment table per space of its vault.

**Status: Partial**: the wire, the hub, the listeners, and the service pass are per space, with the coordinator, the anchor server, the relay, and managed assets. The share command founds shared spaces. Each exchanges with the coordinator, the anchor server, and the desktop that anchors it.

**Handshake rules.**

- `SyncSpaces` names at most 1,024 spaces. Each has an optional 16-byte head digest: a truncated hash of the space id, the selected authorization head, and the stored version vector.
- A device names only spaces whose selected log shows the peer, so the request tells the peer nothing about other spaces.
- The answer names the offered spaces that the hub holds and answers the device in, never a space that was not offered.
- Equal digests mean only that the operation lanes of that space need no exchange. Record exchange and asset collection still run, because the digest does not cover records, unselected branches, objections, yields, fork evidence, kit records, or asset bytes.
- A removed or held device gets no digest.
- The hub answers a request only after it reads the selected log of the named space. The device must be enrolled and not removed there, whatever a handshake said before.
- The hub answers a space it does not hold exactly like one that never enrolled the device (`member_unknown`), so a request cannot probe which spaces exist.
- A hub that serves another vault refuses the device with `vault_mismatch`, whichever space it names.
- Record exchange of a shared space reaches only devices its selected log enrolls or enrolled, because a shared space has devices of other people. The personal space keeps reaching every device.
- A member listener admits the TLS certificates of the devices of every space it holds, then checks each request against the space it names.
- Forwards, member endpoints, and the coordinator contact are served in the personal space only. A shared space answers them empty, except for child space anchors. A desktop that anchors a child space the parent binds names its member endpoints in the parent's hellos. The parent's anchor accepts them only from the desktop the bind points at, reports them to the parent's other members, and dials them itself.

**Assets per space.** Asset files are stored once per vault. A hub serves an asset for a space only while the space reaches it (see [Spaces and binds](../algorithms/sync/spaces.md#assets)).

- An asset the space does not reach gets the answer of an absent file. An upload of a held file the space does not reach is received and verified again, so no request can probe another space's files.
- A peer also learns of the files it delivered itself in that space, so it does not upload them again before the rows arrive.
- A shared space takes uploads only from devices with an active writer in it. An upload stays collectable until a row names it.
- Pending uploads are kept per space and device. A client or relay pass moves only the assets its space reaches, so a space's relay never holds another space's files.

**Pass order.** A pass runs the personal space first and keeps its order, then every active shared space.

- Each shared space seals its own captures right after the personal seal.
- After the personal exchange, the pass runs the `SyncSpaces` handshake with each peer that answered it: the coordinator and the anchor server the personal log names. It uses as many requests as the per-request limit needs.
- For each shared space, the pass then uploads the files the space reaches before the operations that name them, exchanges with each peer, and runs the relay pass when the space's server configuration names a relay. Then it applies, downloads the files the applied operations name, and acknowledges.
- Stability, anchor marks, and the confirmed head come only from the peer that anchors the space. Another peer only holds operations.
- One space per pass, in turn, runs stability and compaction.
- A space that fails or cannot be read reports its own problem and leaves the other spaces and the pass running. A space that cannot be read is left out of the handshake.
- A shared space failure never changes what the personal space waits for. The personal long poll continues, and the next pass tries the failing space again, at most the fallback interval later.

**Relay of a shared space.**

- While the personal log names a relay, the desktop that anchors a shared space with no server names that relay on it, in the founding pass or a later one. It claims the space on the authority of the personal space, then sequences the server configuration.
- A failed claim leaves the space direct, with its typed reason in the space's status. The desktop tries again after a minute, or after an hour when the relay refused it.
- The desktop adopts a claim the relay already holds only when the relay accepts the space's access key and names this desktop's admin key.
- A space that names a server keeps it, so a change of the personal relay does not move it.

**Keys and proposals.** Each active shared space keeps its key epochs like the personal space. The device publishes its device key, and the anchor seals the epochs and the rotations a removal waits for.

- A member hands its proposals to the peer that anchors the space, and deposits the waiting ones, sealed, with the space's relay.
- The anchor reads deposited proposals in its pass, within a bound per window that also counts proposals it reads again. It sequences them with the checks of a direct proposal and drops each from the relay whatever its answer was. Only the log settles a deposited proposal.
- A proposal the log did not settle within 8 days of its signed time is not deposited again. It lapses in the outbox, the space reports it, and the person makes the change again.
- A proposal is sequenced in the space it names, which must be the space of the request, and only by the device that anchors that space. Any other proposal of a shared space gets `NotAnchor`.
- A device that confirms a join of another person's space or of a child space may get no confirmed head directly, because the anchor is out of reach or refused. It then deposits a signed head request in the same lane, and the anchor answers there with a signed log head (see [Sync encryption](../architecture/decisions/sync-encryption.md)). Enough requests of other enrolled devices push a waiting answer out, and the joining device asks again.

**Admin keys.**

- Each shared charter names an admin key derived from its own space id. Relay claims and admin passes of a shared space thus sign with a key unrelated to the personal admin key or another space's key. The bind in the parent log is signed with the parent's admin key.
- A founded charter names the kit admin key that the parent log names at founding, not the parent charter's. The founding anchor then sequences the parent's current recovery encryption key and, after a regeneration, its recovery admin key. The kit and recovery key that open the personal space thus open the new one.

**Reaching the anchor.** A device live in a shared space whose anchor is a desktop other than the coordinator dials that desktop directly. It pins the certificate the space's selected log enrolled. The handshake names to that desktop only the spaces that enroll it. The endpoints come from one of these sources:

- The peer book, which keeps the person's own devices.
- For an anchor of another person: a joined invitation whose anchor address names the same device id and certificate fingerprint as the log's anchor.
- For the desktop that founded a child space: the last report of the parent's anchor.

An anchor that none of these names is not dialed, and the space status reports it as unreachable. After another person hands the anchor over, a member learns no endpoints for the new anchor until a new invitation names it. The status stays unreachable meanwhile. Records and proposals move through the space's relay when it has one; otherwise proposals wait. A signed endpoint hint over the person mailbox is not done yet.

**Anchor restore.** A desktop that anchors a shared space checks that space's own writer record against the space's log before it sequences, as the personal space does, because each space restores on its own. While the database holds less of the space's log than it sealed, the space sequences nothing and reports why. Members return the log within the catch-up window, and after it the anchor continues the space's log in a new epoch. The desktop that anchors the personal space also holds the shared spaces it anchors while the personal anchor is not ready.

**Anchor handover.** A planned handover of the personal space moves each open shared space its old anchor anchors. This applies when the old anchor is a live desktop and the new personal anchor is the same desktop in both logs:

1. The new anchor proposes making itself an admin of the space. It signs with its own admin key of that space as proof that it holds the key.
2. The old anchor alone answers such a proposal, and only for the personal anchor.
3. After an exchange with the old anchor in the same pass, the new anchor seals the space handover with that key.

The move takes one step per space and pass. A space whose move has not completed keeps its old anchor sequencing it. A space a server anchors stays with the server. A kit recovery of the personal space forces, in the same pass and with the same kit, each shared space the lost anchor anchored whose charter names the kit admin key. A space that cannot follow reports why and follows a later kit use.

**Idle spaces.** A shared space is idle when the handshake found it in step and it has no capture left after sealing, no stored operation waiting, no apply due, and no pending outbox entry. An idle space costs its digest in the handshake and exchanges nothing else, except:

- A record exchange when its record store changed or 15 minutes passed.
- An exchange with its anchor while the device anchors a child space it founded there and has not named its listener endpoints in the last 15 minutes or since they changed.
- An exchange with its anchor, at most once a minute, while the space binds a child whose founder it has no endpoint for.

Captures are not attributed to a space before they seal, so a capture that no seal drains keeps every space from being idle.

**Removed and closed spaces.**

- A space whose selected log removed the device stops. It does not seal, acknowledge, compact, or exchange operations, and it keeps the record exchange.
- A space that its log closed, or that a superseded bind closed, exchanges records only, with no files, relay pass, or key epochs.
- A later local edit of a row in a closed space stays on that device and never blocks the seals of other spaces.
- The anchor answers a proposal of a space its log closed as closed, which ends it. It answers a proposal of a space a superseded bind closed as not anchored, which waits.
- A space that closed on the device leaves the pass.

**Purge.** A purge removes a shared space from a device whose person left it or was removed. The join service runs it when a join ends after its import or the person leaves.

1. It deletes, as ordinary personal edits, the rows of always-personal tables that a foreign key would cascade from a purged row, such as the person's read cursors and scheduled messages for the space's conversations. The person's other devices then drop them too.
2. It deletes the rows the space homes and their merge state, without an operation.
3. It deletes the space with its log, keys, and scopes.

The purge is refused while any row the space does not home references one it homes, since a cascade or clear there would change another space unrecorded. The caller clears those references as ordinary edits first. Unsealed edits of the space's rows and its rows offered for recovery are discarded with the space today and only counted. The daily asset collection deletes the space's asset files once no row references them.

**Anchor server.** The anchor server is one vault per process. It is a replica of every space of that vault it holds and whose log enrolls it.

- Its hub checks each request against the log of the space the request names. Its pass applies and acknowledges each space and compacts the personal one, without dialing anyone.
- A hub answers only spaces it already holds. The server receives shared spaces and their charters with the uploaded snapshot, verified through their binds as [carry-forward](#carry-forward-across-replacement) describes.
- It joins spaces founded later through the personal `device_enrollments` table, like the person's other devices.

The operations of a shared space wait for its bind in the parent log, so a parent head that moved makes the apply of the space due. Status is kept per shared space on the device and summed into the one sync status the interface shows. The first problem of a space shows while nothing else is reported.

### Carry-forward across replacement

Snapshot copies and backup restore never lose operations.

#### Preparing the copy

- The source seals pending captures under the write fence before it prepares a snapshot.
- Snapshots carry the full operation log and engine state.
- The copy drops pending captures, which stay in the source and seal there.
- The copy empties local tables, resets local columns to their materialization defaults, and deletes local drafts such as open Focus runs. Those runs publish to the receiver as new rows once closed.
- The cleared copy is rewritten with `VACUUM INTO`, so the archived database keeps no free page of a cleared row.

#### Checking the authorization log of a copy

The receiver does not trust the sender of a copy with the authorization log. Before anything else, it rebuilds the staged record store and admits every stored envelope again against a charter the sender does not control:

- The charter pinned when this device enrolled.
- Otherwise, the charter of the live vault.
- For a recovery through a server, the charter the recovery enrolled under.

A recovery through a server is also bound to the kit:

- The server must answer the kit key and the recovery key of its log before the kit-signed enrollment discloses the kit's admin key. The device refuses an answer that names neither.
- The recovered copy opens only when its log names the kit through the same slot the server answered.
- This binds the copy to a log that knew the kit's public keys before this attempt. It does not stop a server that already learned them.

Other admission rules:

- A join through a server opens the copy only when its log enrolls this device's device key, certificate fingerprint, and admin key as a live admin.
- A copy that holds another charter is refused, and the next source is tried.
- A row whose bytes fail admission is dropped, and the derived authorization state is rebuilt from what remains.
- When the live vault continues the same log, its verified records join the copy, so a sender cannot hide a removal the receiver already holds. After Reset sync state and a new enrollment, the old log merges nothing.
- A coordinator that the local selected log removed or this installation quarantined is not asked for a copy.
- An anchor server rebuilds an uploaded snapshot the same way, under the charter of its setup conversation.

A copy carries the log and rows of every space of the vault. The receiver, an anchor server included, trusts a shared space of the copy only through its parent:

- Once the personal space is rebuilt, each active shared space is rebuilt in parent-first order under its own charter. That charter must name the space and hash to a charter digest that the verified log of its parent binds, or equal the charter the live vault holds for it.
- An active space without a charter is kept only while a verified bind names it and it stores no records.
- An active space under an unverified or closed parent, or that no verified bind names, refuses the copy.
- Closed spaces stay as they are, because they neither seal nor serve.
- The copy forgets which installation the sender was in every space, so the receiver takes part under its own writers.

#### Carrying local operations forward

Before activation replaces the vault, the receiver seals its own captures under the same fence. It exports every operation it stores that the staged database lacks into a bounded device-local bundle, written per space. Captures that cannot be sealed refuse the replacement with an error that names unsealed local changes.

The receiver reads what the staged database lacks from the staged heads, only after it checks them against the live log. It refuses the replacement when it finds any of these:

- A staged writer whose key or device differs from the live writer.
- A staged head of one of this device's writers that differs from the live hash at that sequence.
- A staged head past what the live log holds that is not a stored envelope signed by the key the live log knows.

This keeps a sender from claiming this device's unsent operations to drop them. Other carry rules:

- A copy under another personal charter carries nothing in any space. A new enrollment after Reset sync state thus brings nothing of the old log forward, and every bundle left from it is deleted.
- A shared space whose log differs carries nothing in that space alone.
- A copy that lacks a shared space where this device has local operations refuses the replacement instead of dropping them. The bundle of a space that is no longer active stays on disk.
- The receiver also copies the managed asset files of every registered class that the staged vault lacks and whose bytes match their digest. Assets not yet uploaded thus survive with the operations that reference them.

The bundle is stored and applied in the staged database, then deleted.

- A carried operation of this device that the staged database refuses fails the replacement and keeps the bundle. The writers the live database certifies to this device decide what is its own, not the staged rows.
- Refused operations of other devices are counted and logged, because their own devices still hold them. A refusal never drops the operations behind it.
- The receiver's local tables and columns are then copied from its live database into the staged one. Rows whose references the merged state no longer holds follow their declared delete action, and any other action refuses the replacement.
- All of this runs before the staged database is renamed into place. A failure at any step leaves the current vault in use, and a retry repeats it.
- A bundle a failure leaves behind is included in the next replacement, and imported at service start before the writer check.
- A bundle that is not a regular file within the bundle limit is refused before it is read. Import skips operations already stored.

#### In-place restore and independent copies

- After an in-place backup restore, the writer check creates a successor writer, and captures in the restored database seal under it.
- An in-place restore carries nothing forward. It is allowed only while no other device is enrolled, so no operation exists elsewhere. The replaced database stays in `.database-rollbacks/`.
- An independent copy starts a new space and carries nothing.

### Conflicts, recovery, and controls

#### Convergence and conflicts

- Valid operations converge to identical replicated state on every replica, whatever the delivery order. Causality decides supersession. Clocks only choose the displayed value among concurrent versions. [Sync merge rules](../algorithms/sync/README.md) owns the merge rules and worked examples.
- Sync status names a device whose merged edits carry clocks more than five minutes ahead of local time, with a prompt to check its date and time. Those edits win concurrent changes until the clocks agree.
- Surfaced groups (Quick note title, body, and images) keep concurrent versions as a conflict with a resolution. Other groups resolve silently and deterministically.
- A deletion concurrent with edits keeps those edits as a recovery entry, which can be restored as a new row or discarded. The entry is rooted at the topmost deleted row, carries its cascade descendants, and counts them.
- A row removed under a derived key is never offered for recovery. Its replacement stays live in the merged state, so adding the same key again is the recovery path.
- Resolutions, restores, and discards are ordinary writes, so they replicate and converge like any edit.
- A restore runs the domain restorer in one transaction and closes the entry in a second, so a failed restore leaves the entry open.
- The Quick notes trash purge is a deletion like any other, so an edit made elsewhere to a purged note becomes a recovery entry.

Presentation is keyed by replicated table name:

- Status reports conflicted rows and recovery entries per table.
- The app registers one restorer for every table that can root an entry, and refuses restore and discard for any other table.
- The frontend registry gives each domain its conflict line, recovery labels, and changed notice. Anything a domain does not provide uses neutral sync copy.
- Quick notes and themes register conflict and recovery copy. Preferences use neutral copy.

#### Sync controls in Data settings

Data settings show the sync state, role, last exchange, pending and waiting changes, held operations with reasons, conflict counts, and recovery entries, with Sync now and Pause.

- Pause is device-local and asks for confirmation. It stops exchanges and keeps sealing.
- Every sync row except the recovery kit is dimmed, and the top bar sync icon shows sync is off, in two cases: sync is paused, or a computer keeps its devices off the local network and the vault has no server.
- When sync runs but reaches no other device, such as with Wi-Fi off, the icon shows the same without dimming anything.
- The device list marks a device that stopped answering and shows when it last answered. A device this one dials counts by its last dial. A device that only reaches this device's hub counts as gone after two minutes without a hello or long poll, counted from the start of the app on the coordinator.

Status counts this device's changes the anchor has not confirmed storing, the age of the oldest one, and the superseded versions kept until the anchor confirms what superseded them. An enrolled device shows since when the anchor stopped answering. Settings shows these values. Once the oldest unconfirmed change is 30 days old, Settings suggests taking over the anchor, only on an enrolled admin desktop that can do so.

#### Devices, roles, and quarantine

Data settings list the enrolled devices with their role (admin or member), the anchor, removed devices, and devices this installation quarantined.

- Any device can quarantine another live device except the anchor, and lift the quarantine later.
- On an admin desktop, the dialog says that quarantine also proposes removal, which lifting does not undo once the anchor applies it.
- An enrolled admin desktop can propose removing a device. The coordinator removes devices it paired directly, and proposes removal only for a server.
- The coordinator can make a member desktop an admin.
- An enrolled admin desktop can take the anchor in a planned handover. The coordinator can too while a server anchors.
- Admin controls never appear on members or Android.
- A removed device shows that it was removed and that copies already on it cannot be erased.

#### Proposals and late changes

Proposals wait in an outbox that Data settings list with their state. A refused proposal shows the anchor's reason.

- An anchor that does not know a proposal's entry kind or encoding answers `newer_entry`, which is wire code 32. It differs from `malformed` and `unsupported_entry`.
- A `newer_entry` answer is never final. The proposal shows as waiting for the anchor to update Ganbaru and never lapses by age. Every pass sends it again until an updated anchor sequences it or refuses it for a final reason.
- A lapsed people change of a shared space shows beside its member list. One action proposes the same change again when it still fits the space: the person is still recorded, an addition's invitation is still pending, and its access end is not past.
- A change the space already shows sends nothing. Otherwise the person makes a new one.

Late changes list what each removed device did to a row, up to as many as the outbox holds, with a count of the rest. An admin desktop keeps or discards each one, and a discard asks for confirmation.

- Keeping applies the late values with the local writer before the decision is proposed.
- Values that would not pass validation on a peer are refused and can only be discarded. The same holds for changes to rows only the removed device may write.

#### Recovery kit and anchor takeover

- An admin desktop shows the recovery kit code it still holds, grouped for reading, until the user confirms saving it by typing its last group.
- It can print the code as a page with its QR code, or save it as a plain text file readable only by the current user. Printing keeps the code out of browser storage, logs, and the clipboard.
- The anchor desktop can also make a recovery key. The confirmation says this leaves the printed kit working.
- Any live enrolled desktop can replace the printed kit by entering its code behind a confirmation, and then shows the new kit until it is saved.
- A device that can do neither is told that only an admin computer manages the kit.
- A desktop that is not an admin can enter a kit code while its last exchange succeeded.

Once no pass in the current app run reached the anchor, desktops offer a takeover behind a confirmation:

- An enrolled admin desktop offers to take over the anchor.
- An enrolled desktop that is not an admin offers to use a kit to take it over.
- Each offer can also quarantine the lost anchor and propose its removal.
- The planned handover stays offered, since it still works while the coordinator answers and carries the old anchor vector.

Each open contest shows a card:

- The card shows its cause, the anchor, each candidate with how it was signed and who enrolled its target, and the held devices.
- It offers a contestant its yield, and the anchor its objection or the withdrawal of one, each behind a confirmation.
- On desktops, the kit form in a contest lets the user pick where the kit continues and review the devices to remove. Flooders and forked writers are marked. Devices that a losing branch removed are listed unmarked, with who removed them.

#### Reset sync state

Reset sync state runs from a confirmed settings control, inside the service pass, only on the coordinator or a device outside sync. Vaults whose sync state the current build refuses recover this way. A device outside sync that lost its pairing key, phones included, resets this way so its next start may replace the identity. Until then it founds nothing.

Reset does these things:

- It removes every device enrolled for the vault.
- It clears every engine table, including `sync_seeded_tables`, and keeps domain rows.
- It removes this installation's writer record, anchor pin, discovery keys, carry-forward bundle, and proposal outbox in every space, shared ones included. The next writer derives its key at a new index.
- It clears the anchor's sequenced high-water.
- It keeps this installation's device key, its root secret and so its admin key, any recovery seed still waiting, and the stored kit public keys. Reset is therefore not a remedy for keys copied from this computer.

After Reset:

- The next pass founds a new charter and republishes every current row through capture seeding.
- Every other device pairs again, because it pinned the old charter.
- Every proposal names the hash of the charter its log starts from, so the new anchor refuses proposals signed for the cleared log.
- Content a client changed but never sent before the Reset may not come back with that device's carry-forward bundle when it pairs again. The bundle's operations belong to the cleared log.
- A device that is removed or never enrolled again loses its place in the new log.

Shared spaces stay with their other members, and other people's devices are unaffected. This device leaves them with the cleared tables and keeps the rows of their projects as a personal copy, which the new personal log republishes as personal. Binding the space again in that log with the same charter re-homes the copy at the bind's cutoffs. The space's operations then apply to it again, instead of meeting the rule that refuses a row two spaces claim.

Nothing binds the space again automatically yet. The device needs the charter from a member that kept the space. Every device of the person pairs again after the Reset, so that member is another person's device. This is planned with cross-person membership.

## Target concurrent synchronization

### Architecture

SQLite stays the durable local store. Replicas exchange validated domain operations and immutable assets. They never exchange raw database pages, arbitrary SQL, or unclassified configuration. Foreground saves never wait for the network.

Domain adapters keep composite value codecs, intrinsic validation, and projection ownership. The sync engine owns delivery, causality, and merging. Durable replication, live presence, and executable commands are separate protocols.

Notes text replicates per block as one value with surfaced conflicts, independent of block placement and kind. Character-level collaborative text with Yrs is deferred, so block text stays a surfaced register in shared spaces too. The reason: Yrs keeps deleted items, so a bound on hostile updates that does not gate content leaves blocks that fill and never free.

Adding devices on the local network needs no account or server. An optional user-hosted Rust relay stores encrypted records for delivery across networks and to devices that are offline. Hocuspocus is not used as the relay, because its normal persistence stores Yjs documents on the server and so breaks the encrypted record boundary.

The relay can also hold the person mailbox. The mailbox is created from that relay's own setup code, and one desktop of the person polls it. Invitations, acceptances, code redemptions, ownership offers and answers, checkpoint grants, and child enrollment requests travel through it as sealed messages. [Network and privacy](security/network-and-privacy.md#relay-mailboxes) owns their threat model.

The `ganbaru-sync-contracts`, `ganbaru-sync`, `ganbaru-sync-replica`, and `ganbaru-server` crates exist. The optional `ganbaru-server` binary runs as a relay or as an always-on anchor. Releases ship static Linux binaries and a container image ([Release distribution](../operations/release/distribution.md#self-hosted-server)).

In relay mode, the server follows these rules:

- `relay setup` prints a one-time code. The code holds the endpoints, the pinned certificate fingerprint, and a token that is valid for 10 minutes and claims one space.
- The relay stores sealed records, sealed authorization records, and asset chunks that it cannot open. It keeps each key epoch record as plain signed bytes for members that lag behind.
- It admits a device that signs the TLS session with the epoch relay access key. It registers the next epoch only from a holder of the current one.
- It accepts admin commands that the space admin set signs, with increasing counters.
- An admin of a space claimed with a token can claim more spaces without a token. That admin and an admin of the new space both sign the claim over the TLS session, the new space, and its first credential and admin set. Each claimant has a claim limit, and a space claimed this way cannot claim others.
- It trims records and assets behind per-writer floors, by age in each space, and by one quota per claimant. [Shared spaces](../platforms/server/README.md#shared-spaces) owns how a claimant and its claimed spaces split that quota. The storage limit that the relay reports for a space is the limit that applies to it.
- Operators can list spaces and revoke unused setup codes while the relay runs. They can remove a space only while the relay is stopped, because a running relay keeps space state in memory. The server holds a lock on its data directory.
- Unauthenticated connections are capped at 64 in total and 4 per source (an IPv4 address or an IPv6 /64).
- Authenticated requests reserve their frame and response bytes from one 32 MiB budget. They wait briefly and then answer busy, so buffer memory stays bounded on a small server.

The relay cannot verify that a registered key is the real next epoch key, so the first registration wins. A wrong registration locks the space out of the relay until the anchor repairs it. The repair is an admin-signed command that sets the current epoch and its key (downward, in place, or one epoch up) and deletes every record and epoch entry above it. Neither that command nor the signed read before it depends on an epoch credential, so a closed catch-up window keeps no anchor out. Confidentiality does not depend on the registration, because the relay never holds space keys.

When the selected server configuration names a relay, every unpaused pass also runs a relay pass. The pass does these steps:

1. It authenticates with the newest epoch the device holds.
2. Before it pushes anything, it registers each newer epoch that its chain yields, with the record that opened it.
3. It follows the relay through newer epochs that its chain lacks.
4. It pushes its own sealed records at the current epoch, pulls the records it can open, and moves asset chunks.

Pulled bytes are bounded before decoding and reach the store only through the verified operation path.

A live admin device keeps the relay's admin set equal to the chain's admin keys:

- On every pass, drained or not, it removes the keys its chain took away: removed admins, demoted admin keys, and replaced recovery and kit keys. A key that the chain names live again stays.
- Every other change, adding keys included, waits for a pull that drained the relay. A drained relay has nothing left, refused no record, and trimmed no range of any writer.

Only the device that the chain names as the live anchor repairs the relay's epoch. It repairs only with no removal pending and after it took the relay's epochs ([Network and privacy](security/network-and-privacy.md#relay-encryption) owns why). Every other device stops with a typed problem. The anchor does these repairs:

- It replaces an access key that differs from the key its own epoch key derives.
- It puts its own `key epoch` record back when the relay holds none or another one.
- It moves the relay back from an epoch above every epoch its chain names, when the relay's record for that epoch is missing or provably forged.

A record is provably forged when the rules of the authorization walk refuse it, or an ancestor it continues, at a parent that some stored check-valid chain reaches. Admin roles and removals that no check-valid chain carries never count. So records that a device signed for itself cannot make a real rotation look forged or a forged one look real. A record that those chains admit means the device lags behind a real rotation. A record whose chain the device has not stored stays undecided. The anchor repairs an undecided record only if it already held the relay's epochs, because the members of a later anchor register nothing before it takes them.

The relay is the one exception to LAN-only dialing, and only for the endpoints that the server configuration names. Release builds refuse loopback relay addresses.

Settings shows the last relay pass: records sent and received, files moved and deferred, relay storage, the last time the relay answered, and a typed problem. The undelivered count is the number of this device's own operations that the relay does not hold.

A live admin desktop adds a relay when the user pastes its setup code. The desktop claims the space at the newest epoch key it opened, with the chain's admin keys and the recovery key as the relay admin set. Then it proposes the server configuration. When an admin removes the relay, the desktop first proposes an empty configuration and then asks the relay to drop the space, as a best effort. Other devices show the server, its reachability, and its protocol compatibility read-only.

A desktop that syncs with nothing can add either kind of server. It marks the vault as syncing through a server and waits for the pass to found the space, as a first enrollment does. The marker is device-local, and it also enables sync on a desktop that joined or recovered through a server. A failed add removes a marker that it wrote.

In anchor mode ([Server](../platforms/server/README.md)), `anchor` runs one vault as a headless enrolled replica, and `anchor setup` prints a one-time code. A server never dials peers, so its enrollment runs in reverse. A live admin desktop does these steps:

1. It proves the code and learns the server's device, writer, and admin keys.
2. It proposes the server's enrollment with the server configuration.
3. It uploads a snapshot once the anchor sequenced the proposal.
4. By default, it hands the anchor to the server.

A desktop or phone that syncs with nothing can join the vault of an anchor server with a fresh setup code and no other device. Proving the code takes a shell on the server, and the server already reads the vault and holds an admin key. So the server signs the device's admin enrollment with its own admin key and sequences it. A server that is not the anchor answers so, and the device asks again later with the same code. A desktop copies the vault into a new folder. A phone replaces its vault, and first backs it up unless it is the untouched starter vault.

A server that runs no vault yet answers so. During onboarding, a desktop then adds that server to the vault it chose and hands it the anchor, with the same code. This works because a proof that names no vault binds the code to no vault. A phone cannot found a vault this way and is refused.

The code is spent once the enrollment is sequenced. A retry with the same keys gets the same revision, and other keys for the same device id are refused. Recovery with the kit takes the same path with a kit-signed enrollment, for a server whose admin key no longer counts. Members dial the endpoints that the configuration names, which is the same dial exception as for a relay.

The anchor listener is reachable from the Internet, so it has its own connection budget, separate from the LAN budget:

- 256 unauthenticated connections and 4 per source. 64 of them are kept for sources that recently authenticated or proved a setup secret.
- 256 authenticated connections and 16 per source.
- A connection that neither authenticates nor proves a setup secret within 30 seconds of accept is closed.
- A proven setup moves to a budget of 16 connections and 2 per source, so an upload holds no unauthenticated slot.

### Topology and authority

Content merges without a leader, and any path may deliver signed operations. Only authority is ordered, once per space. [Sync topology and authority](../architecture/decisions/sync-topology-and-authority.md) gives the reasons.

| Role | Meaning |
| --- | --- |
| Coordinator | The desktop that pairs devices, serves their first snapshot copies, and runs the main hub. It founds the space and is its first anchor. It stays coordinator after a handover moves the anchor. |
| Hub | Any member installation that stores and serves operations. Every enrolled member desktop, and a phone while the app is in the foreground, serves its LAN peers over mutual TLS with the certificates its enrollment names. |
| Anchor | The one member desktop or always-on server per space that sequences the hash-chained authorization log of enrollments, removals, roles, admin keys, and handovers. It never gates content. |
| Relay | **Implemented in source.** A self-hosted store-and-forward service for encrypted records. It holds no keys and reads no content, but it sees [some metadata](security/network-and-privacy.md#relay-encryption). It is never an anchor. |
| Always-on anchor | **Implemented in source.** A self-hosted server that runs as an enrolled admin with its own keys and the operation log. So it is also a hub that every network reaches, and a backup. |

Editing and delivery continue while the anchor is unreachable. Only authorization proposals wait. [Writers](#writers) owns the rules for admin keys, removal cutoffs, late changes, quarantine, fork evidence, handover, contests, and the recovery kit. [Exchange](#exchange) owns member listeners and record exchange. [Sync merge rules](../algorithms/sync/README.md#authorization-and-exclusion) owns the pure selection and exclusion logic.

### Storage ownership

Every persisted field has an explicit replication classification, and unknown fields fail closed. Device-bound state that must change atomically with vault data lives in local tables and columns of the vault database. [Table classes and domains](#table-classes-and-domains) owns both rules.

| Domain | Portable data | Device-local data |
| --- | --- | --- |
| Notes | Folders, pages, blocks, databases, templates, comments, suggestions, reactions, Trash, assets | Page history, editor undo, held edits, comment read and mute state, mention delivery, notification settings, block view state, search and link indexes |
| Projects, Calendar, Quick notes | Content, relationships, templates, archive, Trash, retained history, favorites | Recents, current selection, navigation, viewport layout |
| Preferences | Profile, themes, quick-toggle theme pair, language, time format, rhythm defaults, favorites, sidebar orders | Active theme, font family and scale, Calendar view mode, title bar, Notes notification delivery, automatic update notifications and check time, multiline terminal paste confirmation, recents, selection, and collapsed sidebar state |
| Distraction blocker | Rule definitions, daily usage totals per device, block history | Raw usage samples, permissions, application bindings, enforcement state, the native host spool |
| Music | Library items and metadata, roots, which devices link a folder to each root, locations, source collections, playlists and memberships, snoozes, soundscapes and presets, assignments, artwork, and listening statistics per device | Root binding folder paths, availability and file observations, media bytes, sessions and checkpoints, refresh jobs, current playback, volume, routing |
| Chat | Organizational content and work assignments | Drafts, review history, execution processes, provider configuration, credentials, provider homes, terminals, native trust, paths, caches |
| Managed assets | Immutable content and metadata | Transfer staging, local availability, caches |
| Focus | Closed runs with their segments, pauses, and run events; per-device activity rows | Open runs, execution state, receipts, heartbeats, adaptive state, local activity sources, native alarms and effects |

Unsent Chat drafts stay on the device where they were typed.

Portable preferences live in the vault table `vault_preferences`, so a preference change and its outbound record commit atomically. Each key replicates on its own, and concurrent edits of one key resolve without a visible conflict. The profile picture travels as a managed asset that the `profile.image` value names.

User themes replicate one row per theme:

- The seed is fixed at creation.
- Name and icon resolve to the latest edit.
- The editor's content merges as one unit, and concurrent saves surface as a conflict.
- A dismissed engine upgrade keeps the highest version.

Device preferences, device-local Chat settings included, live in a per-vault file in the app config directory. The vault holds no configuration file.

### Transactional operation boundary

Every synchronizable mutation commits its canonical changes, required relational projections, and capture marks together. This includes imports, restores, scheduled jobs, and native background writes. Sealing then turns captures into signed operations. An operation carries a stable identity, the installation writer, causal dependencies, the space, the authorization revision, the key epoch, and the format and manifest versions. This is implemented for replicated tables. Required history and asset references join the boundary as their domains convert. [Capture and sealing](#capture-and-sealing) owns the implemented rules.

UI invalidation and native effects follow the commit. The engine validates incoming operations intrinsically and applies them in bounded transactions with capture suppressed. Operations with missing dependencies stay pending. A relay receipt means delivery to the relay, not that another device committed the change. The UI separates three states: saved on this device, received by the relay, and confirmed on another device.

Authoritative connections use WAL with `synchronous=FULL`, because WAL with `NORMAL` can lose committed transactions on power failure. See [SQLite synchronous](https://www.sqlite.org/pragma.html#pragma_synchronous).

### Conflict semantics

Valid concurrent operations converge in any delivery order. Rejecting whichever operation arrives second is not enough.

- Independent fields merge. Concurrent values for one scalar keep alternatives, a deterministic displayed value, and a visible resolution action.
- Calendar start, end, timezone, and recurrence form one coupled value. A conflict suspends automatic occurrence activation until it is resolved. Reminders and Android alarms follow the winning value.
- A background Android sync pass runs without the app. Reminders, Android alarms, and Guardian rules that it changes refresh when the app next opens. Until then, Guardian keeps enforcing the rules it last applied.
- Notes and project placement use stable identities, a parent reference, and an order key per row. The engine repairs cycles and rows past a maximum depth deterministically from merge state ([Trees and acyclic edge sets](../algorithms/sync/README.md#trees-and-acyclic-edge-sets)). It does not use a [replicated move log](https://martin.kleppmann.com/papers/move-op.pdf), which every replica would have to undo and replay in one order.
- Deletion creates tombstones. Concurrent edits stay recoverable in Trash or conflict recovery. Old operations never silently restore deleted content.
- A table may declare a retention rule beside its deletion policy. Rows that its immutable values select outlive their own tombstone while their parent is shown, as a project's managed working folder does. The rule is a pure read of merge state, so the tombstone stays in the log, no repair is sealed, and replicas that cannot seal agree. A retained row reads as live for references, cascades, capture, and fork restatement. It offers no recovery of its own, and it goes when its parent goes, grouped for recovery under that parent. A retained table surfaces no group, because a tombstoned row stores no conflict mask. Manifest validation refuses a retained table that surfaces one.
- Database property type changes keep incompatible values for resolution.
- History restore writes a safety version and new operations against the current state. It never rewinds causal history.
- Cross-feature actions, such as task scheduling, form one operation group.
- Scheduled messages and other executable jobs have one execution device and stable execution receipts. Receiving their records never executes them; the execution device acts on them. A scheduled message from a peer posts like a local one. Its stored request must repeat its row's channel, thread, and mentions, or it fails with nothing posted.
- Work assignments that a peer queues for this device start without a local acceptance, on a sync notice and on recovery, when the agent can run here. The reason: a vault syncs one person's devices, so a peer's write is the user's own. Removing the device is the mitigation for a lost device. Sharing a vault with other people must first restore a local consent. Synced narrowing still stops queued work ([Chat security](security/chat.md#revocation)).

### Notes editing

Notes writes replace complete block payloads. A block's text replicates as one surfaced value, so concurrent edits to one block's text are a conflict, not a character merge. Received changes commit with their SQL projections in the apply transaction. An open page then reloads around held local edits. It rebases an edit when at most one side changed the block's text, or when both sides changed separate words. Otherwise it offers the choices in [Editor](../features/notes/editor.md#persistence).

Local undo never replays remote changes. Writer IDs are unique across installations, restored copies, and windows. Character-level merging, with relative selections, comment anchors, and shared UTF-16 positions, is deferred.

### Keys and enrollment

Both enrolling devices show a verification code, and the existing device confirms before it releases vault keys ([Pairing and transport](#pairing-and-transport)). The cryptography:

- Direct connections use TLS 1.3 with pinned device identity.
- Operations are signed.
- Relay records and asset chunks use XChaCha20-Poly1305.
- Space key distribution uses HPKE with X25519 and HKDF-SHA256.
- Secrets live in native credential storage or under Android Keystore wrapping.

[HPKE](https://www.rfc-editor.org/rfc/rfc9180.html) alone gives no authorization, replay protection, or downgrade protection, so the composition needs its own review. It has had no external review.

Mutual TLS with pinned device certificates is the confidentiality boundary for direct links over any allowed private or overlay range. Operation signatures give integrity and authenticity, not secrecy. Record encryption applies only on the relay, the one intermediary that stores records without keys, and never on a direct link. An always-on anchor is a member that holds the keys and stores the vault in plaintext.

Enrollment, removal, key rotation, and the kit's envelope of every key epoch follow [Writers](#writers). A removal rejects new operations from the removed device but cannot erase copies that the device already holds.

### Contacts and contact requests

The vault's one person identity is an Ed25519 key pair. The device that has no coordinator pin generates it, on the first sync pass after enrollment or on the first Contacts action that needs it, whichever comes first. Other devices receive the identity row through sync, and their Contacts sealing waits until then. The private key lives in native credential storage on desktop. On Android, it lives in an app-private file sealed under an Android Keystore key, as for the keys in [Writers](#writers).

An enrolled device that holds the identity row but not the key asks the coordinator for it over the authenticated mutual TLS connection. The coordinator releases the key only under these conditions:

- The key is for the vault open on the coordinator.
- The device is enrolled for that vault.
- The coordinator's selected log has not removed the device.
- The log does not hold the device in an anchor handover contest. A held device gets a retryable `device_held` refusal.

The device stores the key only when it matches the public key in its identity row. So every device holds a copy, and removing a device does not erase the copy it already received. Person key rotation is not implemented.

Every message that the person key signs starts with a distinct, prefix-free domain: the card format magic and the contact request, status poll, writer certificate, and space charter domains. So a signature for one kind never verifies as another. Person and writer public keys that encode an Ed25519 point of order dividing 8 are refused when parsed and never verify a signature, because anyone could forge signatures under them.

Contact requests are the only messages that the coordinator accepts without a client certificate. They use the same listener and protocol as pairing. A request carries the signed requester card, the recipient's current card nonce, and a request signature. A status poll carries a signed, time-bounded query, so only the requester learns the outcome. The coordinator follows these rules:

- It verifies signatures before it writes anything.
- It rejects a stale nonce as a revoked card.
- It replaces an earlier pending request from the same key.
- It acknowledges a repeated delivery of a stored request without writing.
- It caps pending received requests and keeps handled requests only for a bounded time and count.
- It answers a blocked requester exactly as it answers an accepted write.
- It persists received requests only while it can write the vault.

On the requester, a status answer applies only to a request that is still pending. So a cancel or block made while a poll is in flight wins. No accepted answer ever clears a block; only an explicit unblock does.

A desktop that finds no LAN path leaves the same request, under the same id and signature, in the mailbox that the card names. A copy that arrives both ways is one request. An answer by mailbox goes only to a request that arrived by mailbox. It counts once, and only for a pending, unexpired request that this person sent to the key that signed the answer ([Collaboration security](security/collaboration.md)). [Network and privacy](security/network-and-privacy.md#current-network-surfaces) records the bounds, and [Contacts and invitations](../features/collaboration/README.md) owns the user-facing behavior.

Contacts, contact requests, and the card replicate concurrently, and every device may write them. The identity row does not replicate this way. Contacts changes resolve without a visible conflict or recovery entry. Polling a sent request records only device state and publishes nothing.

Contact rows follow these merge rules:

- A contact row is keyed by the person public key. So removing a person on one device and adding them again on another settle on one row.
- Removing or unblocking a contact keeps the row with a `removed` standing and no trust, which readers treat as no contact. The row keeps the name and public key so the removal can merge, and a later add revives it.
- Concurrent standing changes rank blocked above removed above active. A block outranks a concurrent removal, accept, or trust edit, and only an explicit unblock undoes it. A removal outranks a concurrent accept or trust edit.
- Within one standing, the narrower trust wins, summed over both scopes. This conservative tie rule keeps a concurrent revocation from being widened back. The cost: a concurrent widening of one scope can lose to a narrowing of the other.

Contact requests follow these merge rules:

- A request answer outranks a pending state, and acceptance outranks every other answer.
- A request deleted on one device while another device answers it stays deleted.
- Duplicate pending requests created on two devices both survive. Lists show only the newest per person and direction, and an answer to one closes the others.
- Accepting a request verifies its stored card signature again, because the row may come from another device.

The card follows these rules:

- Concurrent card regenerations keep the higher card revision while revisions stay below 255, so every device signs the same card afterward. Past 255, concurrent regenerations fall back to the operation clock.
- Admission refuses a card revision above one billion. Regeneration at that bound keeps the revision and still replaces the nonce, so a peer's value can never stop a card from being regenerated.
- Admission refuses a card nonce that does not decode. A snapshot copy can still carry one, so the nonce never decides whether the person identity loads. A card with an unreadable nonce admits no request and cannot be signed, and the key still releases to enrolled devices.
- Showing the local card, regenerating it, or sending a request rotates an unreadable nonce at a higher revision. Other paths do not heal it: a normal sync pass, answering a request, the request status poll, and inbound delivery.
- A repair replaces only the unreadable value it read. So a readable nonce that another device stored in the meantime is kept, not rotated away.

Admission refuses these values on contacts and requests:

- A contact or request key that does not parse as a person key.
- A stored time in any form but the exact one writers produce: a four digit year and a second of at most 59.
- A request whose expiry falls more than its 7 day lifetime plus 1 day of clock tolerance past its creation time.

A snapshot copy skips admission, and a creation time ahead of the clock can pass it. So readers also apply these rules:

- Lists skip a contact or request they cannot show, and leave out a request created more than a day ahead of the local clock.
- Every device closes a pending request that it cannot read as expired.
- Only a device that does not follow a coordinator closes a request past its deadline or created more than a day ahead of its clock. So a follower with a bad clock hides those rows without closing them for the vault.

### Bootstrap, assets, backup, and compaction

Bootstrap transfers a consistent whole-vault snapshot with the full operation log over the LAN sync path, followed by incremental operations. The receiver stages and validates the snapshot before atomic activation ([Snapshot copies](#snapshot-copies) and [Replacing and recovering vaults](#replacing-and-recovering-vaults)). A phone with a different vault keeps it as a recoverable backup. Combining vaults needs an explicit import preview.

Copies come from these sources:

- A first copy comes from the coordinator alone, because the log that names the other members arrives with it.
- For a fresh copy, a device asks the coordinator it enrolled with first. Then it asks any member desktop that its selected log shows as enrolled, not removed, and not quarantined. It dials that desktop through discovery or the peer book, pinned to the certificate that the enrollment recorded.
- A member listener builds a copy the same way as the coordinator. It serves the copy only to a device that its own selected log admits, asking for itself, one device at a time. Phones serve no copies.
- No member, anchor, or coordinator listener serves a copy to a device that a frozen anchor handover contest holds. The refusal is `device_held` and retryable, so the receiver moves to its next source. Copies work again once the contest resolves with the device kept.
- About every 10 seconds, a running copy rechecks that the sender's selected log still admits the receiving device. A device removed or held during a download stops receiving the archive and gets the typed refusal when it asks again. A log that cannot be read lets the copy continue.

A person invited into a shared space starts from a checkpoint instead. This is implemented in source, and the join service drives it. The anchor, or a device of a person who holds `manage_members`, packs the space's charter and every signed operation of the space through its applied heads. The format is `GBCP`, and `ganbaru-sync-contracts` owns the layout. It seals chunks to the invited device's encryption key, as `GBBK` does. It also carries a signature of the builder's device key, because the sealing alone does not authenticate the sender.

A checkpoint carries full history, not compacted state, because compacted versions carry no signature that proves who wrote them. So these sources build no checkpoint:

- A source that compacted operations of the space.
- A space bound over rows that already lived in its parent, until the space's baseline restates them. Only the parent's log carries the versions of those rows.

Child spaces come as separate checkpoints, which the binds of the imported log name.

Import treats every byte as hostile. It runs in one transaction, and a failure rolls it back whole. Import applies these checks:

- The charter must hash to the digest that the invitation names.
- Every operation is stored and applied through the same checks as an exchange: signatures, chain links, enrollment, containment in the space's scope, write rules, and removal cutoffs.
- A key that already lives on the device aborts the import, and so does a scope root that the device already holds.
- The resulting log must enroll the builder with the key that signed, and the importing device with its own key.

Transfer runs on the member listener over the joiner's pinned connection. The listener builds a checkpoint only for a device that its selected log enrolls in a shared space, with no removal pending, and not held. It seals the checkpoint to the encryption key that the log certifies for that device: its latest device key entry, else its person certificate. It never seals to a key that a request names. The joiner fetches the checkpoint in chunks bound to one announced size and SHA-256 digest.

When the joiner cannot reach the anchor, the same sealed checkpoint can travel through the space's relay under a one-time grant:

1. A device that may build the checkpoint uploads it on its authenticated space session, under a random locator and the digest of a fresh fetch secret.
2. The inviter sends the locator, the secret, and the checkpoint's SHA-256 and size to the joiner in a sealed `CheckpointGrant` mailbox message.
3. The joiner holds no space key yet. It opens the checkpoint once by the secret, before any space authentication.
4. The joiner checks the bytes against the sealed digest and size, not against what the relay announces. Then it imports them exactly like a direct fetch.

Any relay failure spends the grant and leaves the join waiting, so a relay cannot end a join. The relay comes from the inviter-signed invitation, never from the grant. Grants stay in memory, so after a restart the join waits for the inviter to grant again.

A joined space is usable only after an exchange with the anchor that the imported log names. The reason: an authentic checkpoint from a manager who was removed since can still be a stale prefix of the log. The import records the imported log head. The space stays joining until that anchor reports a head that this device selects and that extends it. The anchor reports it through `SyncLogHead` on a direct link, or as a signed log head through the relay. A joining space has no writer and no operation exchange, only record exchange.

Managed assets use immutable identities, authenticated hashes, bounded resumable chunks, and atomic publication. Filenames are metadata and never choose destination paths. Structured data syncs automatically. Attachments default to unmetered transfer, with explicit download and offline controls. The LAN exchange implements asset classes, content-addressed names, bounded resumable chunks, verification before publication, and atomic publication ([Exchange](#exchange)). Encrypted manifests and transfer controls are planned.

Backups are implemented as encrypted whole-vault archives in the `GBBK` format, and `ganbaru-sync-contracts` owns the layout:

- A random file key seals fixed-size chunks with XChaCha20-Poly1305. Each chunk is bound to the header digest, its index, and a final-chunk flag, so truncation, reordering, and swapped chunks fail authentication.
- The header wraps the file key twice. The wrap under the current space epoch key lets any enrolled device open the file. The wrap under the recovery kit's encryption key lets the kit alone open it on a fresh install.
- A vault outside sync with no space key writes epoch 0, and only the kit opens it. A vault without a kit cannot write a backup.
- The app reads no plaintext zip backups. The Android replaced-vault copies are the only plaintext archives, and they stay app-private.

Backup creation follows these rules:

- It holds the asset sweep lock until the archive is sealed, reads a consistent snapshot, and never puts plaintext on disk outside private staging.
- Staging that a hard kill or power loss leaves behind is swept before the next backup writes and at startup. Startup also sweeps picked backups and restore staging beside the vault. The next restore into a parent chosen for an earlier independent copy sweeps the restore staging under that parent.
- Archives and restores leave out hidden entries directly under `projects/`, such as `.stfolder` or a trash folder. Project folder names never start with a dot. Git and several coding agents read configuration from a hidden folder in a parent of the folder they run in.

A backup file has no origin authentication. Anyone who holds the recovery public key can write a file that the kit opens. So opening a file proves confidentiality, not authorship, and restore treats the file as content, never as authority:

- Before it reads any row, restore refuses a backup whose database schema differs from the schema that the current migrations create, in any table, index, trigger, or view. So a forged trigger cannot act after the restore.
- It clears the device-local sync rows of every restored backup file.
- The backup's log grants nothing on its own.

Restore has two outcomes:

- **In place.** A backup of the active space restores in place only when all of these are true. Neither the active log nor the backup's log has another enrolled device. The backup names the same charter and the same full recovery public keys as the active vault, admin and encryption both, because a later founding names that admin key. Those keys are the keys of the kit that opened the file. A backup that the epoch key opened needs the active vault's stored kit keys for this comparison. An in-place restore replaces the database under the rollback rules and the writer check ([Carry-forward across replacement](#carry-forward-across-replacement)).
- **Independent copy.** Every other restore makes an independent copy. This includes a backup of the active space that fails the comparison, such as one written before a kit change, so a failed comparison is not a refusal. The copy has a new vault id, sync state reset to a fresh genesis, and no recovery kit, person identity, or contact card. Desktop opens the copy from a folder that the user chooses. Android replaces its active vault.

An Android device that is enrolled now refuses a restore and asks the user to restore on a desktop or to leave sync first. Devices that its log enrolled earlier only make the restore an independent copy. No restore brings back credentials or installation state, rewinds acknowledgements, or resurrects tombstones in a live space.

Compaction requires acknowledged checkpoints. Operation body compaction is implemented ([Exchange](#exchange)).

Asset collection is implemented. One sweep per vault per day covers every asset class that the manifest registers. It deletes a content-addressed file only when all of these are true:

- No live row, retained version, undecided late change, or displaced version references the file.
- No row of a device-only (`Local`) table names the file through a manifest-declared asset column. Such a column holds a bare digest of one class, a `{class}:{sha256}` asset id of the classes the column lists, or a JSON path to either.
- No transfer touched the file within a day.
- The file is older than a day.

The sweep and every whole-vault archive (backup and snapshot copy) share one process mutex. So an archive never reads a half-collected asset set, and backups need no persistent asset pins.

Automatic backups are a per-device setting in the vault's device preferences. The setting is off by default, never replicates, and needs a recovery kit to turn on. Automatic backups follow these rules:

- While the app runs, one background loop writes a backup every six hours, daily, or weekly.
- A backup missed while the app was closed is written soon after the next start.
- A failed attempt is retried after an hour and shown in Settings > Sync.
- Vault writers keep running during the backup, because the database is a consistent snapshot and the vault transition reservation keeps the vault in place.
- Desktop writes by default to a folder beside the vault, named after it with ` Backup` appended. Android writes to a Documents folder named the same way. The user may pick another desktop folder outside the vault, or an Android document tree that the app keeps write access to.
- File names carry a tag of the vault id. After each backup, the folder keeps the five newest automatic backups of that vault and touches no other file.

Vault replacement fences writers within one process. `vault.lock` keeps every other Ganbaru process out of the vault ([Table classes and domains](#table-classes-and-domains)).

### Settings and Android delivery

Settings shows these items:

- Your devices with their roles, and the anchor.
- On the coordinator, each device's last acknowledgement.
- Connection method, last successful sync, pending and unconfirmed changes, conflicts, recovery entries, late changes, and the recovery kit.
- Pause, retry, quarantine, removal, and reset controls.
- Relay delivery counts, while the space uses a relay.
- The server, with relay and anchor setup and removal.

Unavailable assets and the same controls during onboarding are planned. [Conflicts, recovery, and controls](#conflicts-recovery-and-controls) owns the implemented controls.

The sync status carries the network class (local or overlay) and the address of the coordinator that an enrolled device last reached in this app run. It also carries the degraded reasons that the device can detect:

- Android background and standby restrictions.
- A connection refused because local network access is denied.
- A Linux firewall that blocks the coordinator listener or a member listener.
- On an enrolled desktop whose browse found nothing, a firewall that may block discovery.

Settings shows each reason with its recovery action where the app has one. A blocked listener is left to the Local network access switch, which owns that grant.

Android background sync follows these rules:

- It uses WorkManager only, never a foreground service. The app manifest removes the WorkManager foreground service.
- Background passes dial and never listen. Only the visible app serves other members.
- Views left loaded while a background pass applied rows reload when the app returns to the foreground.
- A background pass runs only while the vault is enrolled with other devices and the active network has a Wi-Fi, Ethernet, or VPN transport. Cellular alone cannot reach a LAN coordinator.
- While the space uses a relay, relay passes run on any connected network, on the same triggers: periodically, after a network change, and when the app goes to the background with pending changes.
- User background restriction and the restricted standby bucket show as degraded connectivity, with a link to battery settings. Battery optimization alone does not, because WorkManager still runs in Doze maintenance windows.
- Background service availability never establishes focus or idle activity.

## Delivery and acceptance

| Milestone | Status | Remaining work |
| --- | --- | --- |
| Focus correctness and contracts | Partial | Live companion status; each device owns its own runs, and remote Focus control is deferred |
| Durable mutation and storage boundaries | Partial | Scoped preferences and capture coverage for the remaining domains |
| Device enrollment and snapshot bootstrap, with every device writing every synced domain and no vault owner | Implemented | Physical multi-device acceptance; checkpoints from compacted history (anchor-signed) are planned |
| Acknowledgements, stability, dormancy, operation body compaction, managed asset collection, and the vault lock | Implemented | Physical multi-device acceptance and release-profile budget measurements |
| Concurrent replication of Quick notes | Implemented | Physical multi-device acceptance |
| Concurrent replication of portable preferences and the profile picture | Implemented | Physical multi-device acceptance |
| Concurrent replication of user themes | Implemented | Physical multi-device acceptance |
| Concurrent replication of contacts | Implemented | Physical multi-device acceptance |
| Concurrent replication of the Music library | Implemented | Physical multi-device acceptance |
| Concurrent replication of Projects | Implemented | Physical multi-device acceptance |
| Concurrent replication of Calendar | Implemented | Physical multi-device acceptance, including Android reminder rescheduling |
| Concurrent replication of Focus history and device activity | Implemented | Physical multi-device acceptance |
| Concurrent replication of distraction rules, usage totals, and block history | Implemented | Physical multi-device acceptance, including the first Android build of the Guardian export |
| Connectivity: address refresh, DNS-SD discovery, overlay networks, firewall scopes, and Android background sync | Implemented | Physical multi-device acceptance, including the first Android build of the background sync module |
| Concurrent replication of the Notes structure, databases, comments, suggestions, and assets | Implemented | Physical multi-device acceptance; text merging is planned |
| Concurrent replication of Chat organizational content | Implemented | Physical multi-device acceptance |
| Anchored authority and LAN peer exchange | Implemented | Physical multi-device acceptance |
| Concurrent secure local sync | Partial | Typed bootstrap and physical multi-device acceptance |
| Encrypted backups | Implemented | Physical acceptance on desktop and Android |
| Delivery beyond the LAN | Implemented | Physical acceptance of the relay and the always-on anchor, including the budgets that need a real network, an arm64 server, and Android ([results](../performance/results.md#sync-server)) |

Required tests cover these cases:

- Reordered, duplicated, delayed, and interrupted delivery.
- Text and tree convergence.
- Deletion, undo, and history restore.
- Crashes at persistence and acknowledgement boundaries.
- Full disks, corrupt staging, and missing assets.
- Invalid identity, signatures, invitation replay, revocation, key epochs, payload bounds, and protocol versions.
- Anchor handover failure and expired commands.
- Duplicate jobs.
- Long-offline replicas, compaction, restored backups, and cloned writers.

Queues and caches stay bounded. Pairing, key lifecycle, native bridges, and remote capabilities need a security review. [Network and privacy](security/network-and-privacy.md#sync-security-reviews) summarizes the internal reviews and their open follow-ups. The relay cryptography has had no external review. Physical Android and desktop acceptance covers sleep, force-stop, reboot, permissions, manufacturer restrictions, clock changes, and disconnected use.
