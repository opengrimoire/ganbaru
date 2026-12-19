# Spaces and binds

**Status: Reference.** The sync engine implements these rules, and its tests and simulation cover them. The app founds shared spaces for Notes pages, projects, Chat channels, and Chat conversations. Every other row replicates in the personal space. [Sync merge rules](README.md) owns merging inside a space. [Collaboration space decisions](../../architecture/decisions/collaboration-spaces.md) gives the reasons behind the design.

## Model

- **Space.** A replication unit with its own writers, operation log, and authorization log. A vault has one personal space. A shared space hangs from one scope root row and records the space it was carved out of as its parent.
- **Home.** Every replicated row lives in exactly one space, recorded with its merge state. All spaces share the one vault database.
- **Writer.** A writer key belongs to one space. A device that holds several spaces has one writer in each.
- **Bind.** An entry of a space's authorization log that moves the rows under a scope root into another space.

Related log entries:

- A child space entry is a bind that also introduces the child space by its charter digest.
- A member child entry does the same for a private Chat channel or conversation that a member founds. The member's device signs it, and it names the member as founder. The parent's anchor sequences it only for a live device of an active member of a shared space, and with `manage_channels` for a channel.
- A child anchor entry repoints a member child at the device that took its anchor. The anchor sequences it only with proof from the child's log that ends in a handover to that device at a higher epoch.
- A scope bind entry names a space the replica already records.

## Home resolution

[Home spaces](README.md#home-spaces) owns the walk to the nearest scope root. An active root resolves to its space, and a root whose bind has not settled resolves as pending. A row that reaches no root is personal. A malformed walk is unresolved and never placed in a shared space.

## Seal firewall

A captured change seals into a space only when its row lives there. The seal resolves the home of every planned change twice: with the resolver over merge state, and with a separate walk over the recorded homes and scope roots. Both read the values the seal is about to publish. A change seals when both agree on the space being sealed, and the recorded home, if any, is that space.

- A change under a pending scope keeps its capture until the bind settles, so it never seals into the parent space.
- A change under a root its device holds back keeps its capture until a bind of the root applies or the person releases it. See [Fresh roots](#fresh-roots).
- A change of another space keeps its capture for that space's seal. A local deletion stays deleted until then instead of being written back from merge state. So a deletion that cascades across a space boundary reaches each space in either seal order.
- A cascaded deletion names as its cause only a deleted row of its own space. Across a boundary, a local deletion seals tombstones without a cause. So no operation names a row of a space its members may not hold.
- A cascade never hides a row across a space boundary, so no replica repairs one. Only the deleting device ends that row, by sealing the tombstone in the row's own space. A concurrent edit there is still offered for recovery.
- A change whose walks disagree, do not resolve, or would move its row across spaces is refused and reported.

Before anything is signed, the seal checks the finished change list once more with the separate walk alone. A change that does not live in the sealed space aborts the seal.

## Containment

A replica applies an operation of a space only when every change stays in that space:

- A write or tombstone needs the row's recorded home to be the operation's space.
- A create needs any recorded home of its key to be that space. Its planned home, resolved with the operation's own values, must be that space as well.
- A write that names a new parent must leave the row in the space.
- A parent declared as "the row that references this one" allows one referrer. The decision uses only what the operation's causal context saw, so it does not depend on arrival order.

An operation that breaks containment is held as invalid, and its writer's later operations wait behind it.

Containment never follows the parents of a row whose table can root a share. So such a row in a shared space keeps the parent its creator sealed. A replica shows that parent only when it lives in the same space, in the space's recorded parent while the parent's log binds the space, or in a space with the same owner. Otherwise the reference shows as unavailable, so a share never files itself under a row of a space that never authorized it.

### Key collisions

A create of a key whose recorded home is another space is a key collision, not a containment failure.

- The first applied creation keeps the row. The losing creation is recorded and skipped, while the rest of the operation applies.
- Later changes of that space to the key, or to rows whose planned walk passes it, are skipped when their writer made the recorded creation or their context covers it. A write with no such recorded creation stays invalid.
- The same holds when a bind moved the key's home under the operation's space. A key collision past the bind's cutoff is recorded and skipped, never held, so a creation cannot stop a writer of that space.
- Replicas that met the creations in different orders keep the row in different spaces. So each recorded collision is a recovery entry that an admin resolves.
- A reseal past a removal cutoff drops the collisions of the removed operations with their other effects.

## Assets

A space reaches an asset while a row homed in the space retains a version that references exactly that asset by class, digest, content type, and size. The row must be live, or offered for recovery through a version that a writer of that space sealed, and not excluded by the space's baseline.

Every retained version indexes its references. So a tombstone stops the reach, and a bind carries the reach to the bound space with the row. The index records a fingerprint of the domains' asset rules. When the fingerprint differs, the next engine write rebuilds the index. Until then nothing is reachable, so a stale index fails closed. The hub serves an asset for a space only while the space reaches it.

## Superseded binds

When a chain reselection drops a bind that had already applied, the rows it moved stay in the bound space. The replica records the dropped bind as a recovery entry. The bound space, and every space carved out of it, is then closed. It seals nothing, applies operations without a local writer, and refuses row restores, late change decisions, and fork re-seals. It is not served to other devices. Authorization records still exchange, so admins can resolve it.

## Binds

The anchor of a space sequences a bind with cutoffs: the applied sequence of every writer of the space at that moment. The anchor refuses a bind when:

- Its root neither lives in the space nor is a fresh root.
- Its child space charter does not match.
- Another bind already names its space or root.
- Its space is four levels below the personal space.

The founding device writes the child's signed charter to its writer folder before it proposes the bind. A founding interrupted after the bind sequenced resumes from that charter. A founding interrupted before is dropped and founds again.

Every replica settles a bind the same way, once it has applied the log's operations through the cutoffs:

1. Row changes it applied past the cutoffs are rolled back, so the bind is judged on the state at the cutoffs.
2. A bind whose root did not live in the space then and is not a fresh root, or whose charter does not match, is void and moves nothing.
3. Otherwise the scope becomes active and every row that resolves through the root is re-homed into the bound space. The versions those rows carry become base versions there: every version written in the bound space supersedes them.
4. The rolled back operations apply again against the settled homes.

### Fresh roots

A private channel or direct conversation shared with chosen people binds into its child space before any of its rows seal into the parent.

- **Hold.** Its device holds the root from its creation. Every row that walks to the root keeps its capture, so no seal of another space carries it. The hold never replicates, but snapshot copies and Reset sync state keep it.
- **Fresh bind.** A child space bind whose root did not live in the space at its cutoffs is fresh when its root key, of the creator-bound form, commits to its founder. The founder is the person who owned the space at the bind's revision. For a member child entry, the founder is the person whose live device signed it.
- **Anchor check.** The anchor also requires that it holds no row of the root in any space.
- **Same verdict.** The freshness rule reads only the signed log. So every replica settles the bind alike, whether or not it ever saw the root.
- **After the bind.** A fresh bind activates the scope and releases the hold. The root's rows then seal into the bound space.
- **Refused or released.** A refused bind leaves the rows held until the person retries or releases them. A root released without a bind seals into the parent. A root deleted in the transaction that releases it seals nothing, neither its rows nor their deletion.
- **Privacy.** The bind is public to the parent's members. They learn that a child exists under a fresh root, its scope kind, how many there are, and the revision that founded it. The root key commits only to its creator, so the child's other people, its name, and its rows stay hidden. A keyed root digest would hide the kind and count too, and is not built.

Creates of roots follow these rules:

- A later Create of the root in the parent by a writer that saw the bind is held as invalid. A Create by a writer that did not see it is skipped past its cutoff. This holds on members of the bound space and on replicas outside it alike.
- In every shared space, a Create of a row of a table that roots scopes is denied when its creator-bound key does not commit to its writer's person. So nobody but its creator creates a fresh root, in its own space or a sibling one. The rule reads only the change, so every replica judges it alike whatever logs it holds.
- Only the space's owner creates these rows that root a space: the root the space's charter hangs the space from, and every root its log bound into a child space up to the operation's revision. In a space hung from a channel or a conversation, this also covers every channel and conversation. The exception is a row under a creator-bound key of the writer's own person.

A Create is not judged against the authorship of the row it replaces. Without the last rule, a member could re-Create a shared page, channel, or conversation under its plain key and win the merge with a later clock. That would take it out of its project. The rule reads the charter, the log's binds, and the owner at the operation's revision, so the order in which replicas meet the operations does not matter.

### Baseline

A moved row is uncovered when its bound space holds no creation by one of its writers. A member without the parent's log has never received such a row.

The device of the sharer that anchors the bound space emits the baseline. So exactly one device does it at a time, and a handover moves the duty with the anchor. The emitter's seals of the bound space first restate every live uncovered row as a Create with the winning value of each group. They go in manifest table order, bounded like any seal, until no uncovered row remains.

A Create of the bound space that carries the base winner of every group the base holds, and nothing else, restates the base exactly. It supersedes the base versions of every group, immutable ones included. So the sharer's other devices end with the same versions and creator as a member that received the row only through the bound space. The base froze at the cutoffs on every replica that holds it, so all decide alike.

- **Verdict.** Every replica that holds the base judges each uncovered row once, from the base, as restatable or excluded, and keeps the verdict.
- **Excluded rows.** A row is excluded when its base creator is not the sharer, as for a row another person created. It is also excluded when the write rules deny its Create to the sharer's writer, such as a row in an agent's name. A row is also excluded when its value is invalid, or when it names an excluded row.
- **Effect of exclusion.** An excluded row is never restated. Every change to it in the bound space is skipped as a key collision. A checkpoint leaves it out, so the space stays joinable. Each excluded row is a recovery entry.
- **Share check.** Before founding a space, the sharer's device lists the excluded rows by table, key, and reason. It refuses the share when any exist.
- **Who supersedes.** Only a writer of a device of the sharer supersedes a base, and only with an exact restatement of a row judged restatable. So no writer takes over another person's row or its creator.
- **Waiting edits.** No device seals a change of an uncovered row, or a change that names it, into the bound space before the baseline covers it. The capture stays, and the local edit stays in the domain row. It seals after the baseline, which it then supersedes.
- **Racing Creates.** A replica that holds the base also holds a received Create or write of an uncovered restatable row from any writer but the emitter, until the baseline covers the row. So a Create that races the baseline enters afterwards as a concurrent Create, as it does on a member without the parent's log.
- **Deleted before the baseline.** A row deleted after the bind and before the baseline is not restated. The emitter seals its tombstone instead. A member without the parent's log skips a tombstone of a row it never received from the sharer.
- **Moved as tombstoned.** A row moved already tombstoned is not restated, so deleted content does not reach new members. A published key is never created again, so a restore writes a new row. That row seals once the rows it names are restated. Only the emitter's restatements pass as Creates of uncovered rows.
- **Moved as removed.** A set member is a derived-key row, which is never tombstoned. A set member moved already removed, with an existence that records a removal, is excluded when the baseline may not restate it. This does not refuse the share or name a recovery entry, since the row holds nothing anyone sees.
- **Assets.** Assets follow the restated versions as any version's references do.
- **Concurrent emitters.** Around an anchor handover, two emitters can restate the same values from the same cutoffs. Each Create matches the base, and both are kept as concurrent Creates of one key.

Stopping sharing closes the space and leaves every row, restated or not, where it is.

After the bind:

- A change of the old space to a moved row is admitted as a base change through its writer's cutoff, and skipped past it.
- A device whose own change was skipped captures the row again. Its next seal publishes the change in the bound space.
- An operation that changes a moved row is held as invalid when its header and context prove its writer had settled the bind.
- Row changes past a cutoff wait while a bind is pending.
- Operations of a bound space wait until a bind into it has applied.

### Worked example

A vault holds project P with tasks T1 and T2 in the personal space. Device A is the anchor and device B is offline.

1. The anchor has applied A through sequence 5 and B through sequence 3. It sequences a child space entry that binds P into space S, with cutoffs A:5 and B:3.
2. Offline, B had sealed B:4, which renames T1, and B:5, which creates T3 under P. Both are personal operations past B's cutoff.
3. Every replica that settles the bind moves P, its sections and statuses, T1, and T2 into S. Their values through A:5 and B:3 are the base of S.
4. B:4 and B:5 reach the other replicas later, or were already applied and are rolled back. Either way their changes are skipped, because T1 moved and T3 resolves through P.
5. When B settles the bind, it captures T1 and T3 again. A's baseline restates P, its sections and statuses, T1, and T2 in S, and once B applies it, B seals the rename and the new task with its writer of S. Every member of S receives them there.

A replica that met B:4 before the bind and one that met it after end with the same rows in the same spaces. The simulation runs this with random edits, binds, and exchange orders across several spaces per replica.

## Known gaps

These are limits of the current engine, not intended behavior. None of them places a row in two spaces.

- **A key created in two spaces.** Replicas that met two creations of one key in different orders keep the row in different spaces until an admin resolves the recovery entry; there is no automatic resolution yet.
- **A bind of a superseded chain.** A dropped applied bind closes the whole bound space rather than only its scope, and the space stays closed even if a later reselection brings the bind back, until an undo exists.
- **No emitter.** While the bound space's anchor is not a device of the sharer, no baseline seals, and changes of uncovered rows from other writers wait on replicas holding the base.
- **A delete around a handover.** A delete of a moved row sealed concurrently with the other emitter's restatement of it may leave the row live on some replicas and deleted on others.
- **Merge state from a space the replica does not hold.** A base version or tombstone whose writer belongs to a space the replica does not record makes the apply fail with a corrupt state error. This cannot happen while base versions reach a replica only through a bind it applied from the parent's log, which a member holding a space without its parent never receives.
- **A bind that never settles.** A bind whose cutoffs name operations that never arrive keeps the row changes past its cutoffs waiting, and local seals behind them.
- **A writer outside the bound space.** A device may have a skipped change that belongs in a bound space it is not a member of. It keeps the capture and cannot seal it. An example is a device that deletes a project whose cascade reaches a channel space it does not hold, so members of that space keep the channel. No recovery entry is written yet for this case, or for a change under a void bind.
- **Held roots.** A void fresh bind cannot be retried with the same root, since its space is taken. Releasing a hold is device-local. A copy, or a backup restored as a detached vault, that carried the hold keeps the root's rows held until it releases them too.
- **Depth from local parents.** The four level limit follows the parent each replica recorded for a space, so it holds only where the parents are known.
