# Spaces and binds

**Status: Reference.** The sync engine implements these rules, and its tests and simulation cover them. The app founds shared spaces for Notes pages, projects, Chat channels, and Chat conversations. Every other row replicates in the personal space. [Sync merge rules](README.md) owns merging inside a space. [Collaboration space decisions](../../architecture/decisions/collaboration-spaces.md) gives the reasons behind the design.

## Model

- **Space.** A replication unit with its own writers, operation log, and authorization log. A vault has one personal space. A shared space hangs from one scope root row and records the space it was carved out of as its parent.
- **Home.** Every replicated row lives in exactly one space, recorded with its merge state. All spaces share the one vault database.
- **Writer.** A writer key belongs to one space. A device that holds several spaces has one writer in each.
- **Bind.** An entry of a space's authorization log that moves the rows under a scope root into another space.

Related log entries:

- A child space entry is a bind that also introduces the child space by its charter digest.
- A member child entry does the same for a private Chat channel or conversation that a member founds. The member's device signs it. The parent's anchor sequences it only for a live device of an active member of a shared space, and with `manage_channels` for a channel.
- A child anchor entry repoints a member child at the device that took its anchor. The anchor needs proof from the child's log of a handover to that device at a higher epoch. While the person of the device that the bind names is still a member, only that person's devices move the bind. After that person leaves, only the device that took the anchor moves it to itself.
- A scope bind entry names a space the replica already records.

## Home resolution

[Home spaces](README.md#home-spaces) owns the walk to the nearest scope root. An active root resolves to its space, and a root whose bind has not settled resolves as pending. A row that reaches no root is personal. A malformed walk is unresolved and never placed in a shared space.

## Seal firewall

A captured change seals into a space only when its row lives there. The seal resolves the home of every change twice, over merge state and over the recorded homes, with the values it is about to publish. A change seals only when both agree on the sealed space.

- A change under a pending scope keeps its capture until the bind settles, so it never seals into the parent space.
- A change under a root its device holds back keeps its capture until a bind applies or the person releases it. See [Fresh roots](#fresh-roots).
- A change of another space keeps its capture for that space's seal. So a deletion that cascades across a space boundary reaches each space in either seal order.
- A cascade never hides a row across a space boundary. Only the deleting device ends that row, by sealing a tombstone in the row's own space. A concurrent edit there is still offered for recovery.
- A cascaded tombstone names as its cause only a deleted row of its own space. So the first row past a boundary has no cause, and no operation names a row of a space its members may not hold.
- A change whose walks disagree, do not resolve, or would move its row across spaces is refused and reported.

Before signing, the seal checks the finished change list once more, and any change outside the sealed space aborts the seal.

## Containment

Deleting a Chat channel deletes its conversation only when both rows live in the same space.

A replica applies an operation of a space only when every change stays in that space:

- A write or tombstone needs the row's recorded home to be the operation's space.
- A create needs any recorded home of its key, and its planned home from the operation's own values, to be that space.
- A write that names a new parent must leave the row in the space.
- A parent declared as "the row that references this one" allows one referrer, judged only from what the operation's causal context saw.

An operation that breaks containment is held as invalid, and its writer's later operations wait behind it.

Containment never follows the parents of a row whose table can root a share. A replica shows such a row's parent only when it lives in the same space, in the space's recorded parent while that parent binds the space, or in a space with the same owner. Otherwise the reference shows as unavailable, so a share never files itself under a row of a space that never authorized it.

### Key collisions

A create of a key whose recorded home is another space is a key collision, not a containment failure.

- The first applied creation keeps the row. The losing creation is recorded and skipped, while the rest of the operation applies.
- Later changes of that space to the key are skipped when their writer made the recorded creation or their context covers it. Any other write stays invalid.
- A create of a key a bind moved, by a writer that saw the bind, is a key collision too. It is recorded and skipped, never held, so a creation cannot stop a writer of that space.
- Replicas that met the creations in different orders keep the row in different spaces. So each recorded collision is a recovery entry that an admin resolves.

## Assets

A space reaches an asset while a row homed in the space retains a version that references exactly that asset. The row must be live, or offered for recovery through a version a writer of that space sealed, and not excluded by the space's baseline. The hub serves an asset for a space only while the space reaches it.

So a tombstone stops the reach, and a bind carries the reach to the bound space with the row. A stale reference index reaches nothing until it is rebuilt, so it fails closed.

## Superseded binds

When a chain reselection drops a bind that had already applied, the rows it moved stay in the bound space. The replica records the dropped bind as a recovery entry. The bound space, and every space carved out of it, is then closed:

- It seals nothing and applies operations without a local writer.
- It refuses row restores, late change decisions, and fork re-seals.
- It is not served to other devices.

Authorization records still exchange, so admins can resolve it.

## Binds

The anchor of a space sequences a bind with cutoffs: the applied sequence of every writer of the space at that moment. The anchor refuses a bind when:

- Its root neither lives in the space nor is a fresh root.
- Its child space charter does not match.
- Another bind already names its space or root.
- Its space is four levels below the personal space.

The coordinator desktop founds and anchors every space under the personal space, also while another device anchors the personal space, such as a server with a full copy. The signed bind then waits in the outbox until that anchor sequences it. The desktop sends it only after the anchor stored the desktop's operations, so the anchor holds the root. The founding finishes when the bind lands, and a repeated request resumes it.

Every replica settles a bind the same way, once it has applied the log's operations through the cutoffs:

1. It rolls back row changes it applied past the cutoffs, so the bind is judged on the state at the cutoffs.
2. A bind whose root did not live in the space then and is not a fresh root, or whose charter does not match, is void and moves nothing.
3. Otherwise the scope becomes active, and every row that resolves through the root moves into the bound space. The versions those rows carry become base versions there, which every version written in the bound space supersedes.
4. The rolled back operations apply again against the settled homes.

After the bind:

- A change of the old space to a moved row is admitted as a base change through its writer's cutoff, and skipped past it.
- A device whose own change was skipped captures the row again and publishes the change in the bound space.
- An operation that changes a moved row is held as invalid when it proves its writer had settled the bind.
- Row changes past a cutoff wait while a bind is pending.
- Operations of a bound space wait until a bind into it has applied.

### Fresh roots

A private channel or direct conversation shared with chosen people binds into its child space before any of its rows seal into the parent.

- **Hold.** Its device holds the root from its creation. Every row under the root keeps its capture, so no seal of another space carries it. The hold never replicates, but snapshot copies and Reset sync state keep it.
- **Fresh bind.** A child space bind whose root did not live in the space at its cutoffs is fresh when its root key commits to its founder. The founder is the person who owned the space at the bind's revision, or for a member child entry, the member who signed it.
- **Anchor check.** The anchor also requires that it holds no row of the root in any space. The freshness rule itself reads only the signed log, so every replica settles the bind alike.
- **After the bind.** A fresh bind activates the scope and releases the hold. The root's rows then seal into the bound space.
- **Refused or released.** A refused bind leaves the rows held until the person retries or releases them. A released root seals into the parent, unless it is deleted at the same time.
- **Privacy.** Parent members learn that a child exists under a fresh root, its scope kind, how many there are, and the founding revision. The root key commits only to its creator, so the child's other people, its name, and its rows stay hidden.

Creates of roots follow these rules:

- A later Create of the root in the parent by a writer that saw the bind is held as invalid. A Create by a writer that did not see it is skipped past its cutoff.
- In every shared space, a Create of a row of a table that roots scopes is denied when its creator-bound key does not commit to its writer's person. So only its creator creates a fresh root.
- Only the space's owner creates the root the space hangs from, and every root its log bound into a child space up to the operation's revision. In a space hung from a channel or conversation, this covers every channel and conversation. The exception is a row under a creator-bound key of the writer's own person.

Reason for the last rule: without it, a member could re-Create a shared page, channel, or conversation with a later clock and take it out of its project. These rules read only the change, the charter, and the log, so replicas judge them alike in any order.

### Baseline

A moved row is uncovered when its bound space holds no creation by one of its writers. A member without the parent's log has never received such a row. The baseline restates these rows in the bound space.

The sharer's device that anchors the bound space emits the baseline, so exactly one device does it at a time. A handover moves the duty with the anchor. The emitter's seals first restate every live uncovered row as a Create with the winning value of each group, until no uncovered row remains.

Only a writer of a sharer's device supersedes a base, and only with a Create of a restatable row that carries exactly the base winner of every group. That Create supersedes every base version, immutable ones included. So no writer takes over another person's row, and every member ends with the same versions and creator.

- **Verdict.** Every replica that holds the base judges each uncovered row once, from the base, as restatable or excluded.
- **Excluded rows.** A row is excluded when another person created it, when the write rules deny its Create to the sharer, when its value is invalid, or when it names an excluded row. An excluded row is never restated, every change to it in the bound space is skipped, and it is a recovery entry.
- **Share check.** Before founding a space, the sharer's device lists the excluded rows and refuses the share when any exist.
- **Waiting edits.** No device seals a change of an uncovered row, or one that names it, into the bound space before the baseline covers it. The local edit seals after the baseline.
- **Racing Creates.** A replica that holds the base holds back another writer's Create or write of an uncovered row until the baseline covers it. The Create then enters as a concurrent Create.
- **Deleted rows.** A row deleted before the baseline, or moved already tombstoned, is not restated, so deleted content does not reach new members. A derived-key row moved already removed is excluded without refusing the share.
- **Concurrent emitters.** Around an anchor handover, two emitters can restate the same values. Both are kept as concurrent Creates of one key.

Stopping sharing removes the other people and leaves every row, restated or not, in the space.

### Kept base

An open channel of a shared project becomes private through an `Explicit` child bind of its existing root. The founder cannot restate this channel, because other people created most of its rows. Its people do not need a restatement either, because everyone in the child is a member of the parent and holds the parent's log. So such a bind keeps its base instead.

A bind keeps its base when it moves a channel or conversation that already lives in the parent, the parent is a shared space, and the child is restricted. Each replica records the outcome in `sync_binds.base` when the bind settles:

- **Restated.** The founder's baseline covers the rows, as above.
- **Kept.** The parent's operations up to the cutoffs count as creations in the child. Each row keeps its versions, its creator, and its author. Nothing is restated and no row is excluded.
- **Dropped.** The device held the rows as kept and removed them, because the child does not list its person.

These rules hold for a kept child:

- **Dropping.** A device drops the rows only when the child's anchor answers that the child does not list its person. No answer, or an answer that the child is still catching up, keeps them. A drop removes the rows and their merge state, and no operation of the parent brings them back. The parent's log stays, so the device keeps the signed operations it already had.
- **Restoring.** When the person is admitted later, the import of the child's checkpoint first rebuilds the rows from the parent's log up to the cutoffs, and then applies the child's operations.
- **Checkpoint.** An import waits while the bind is pending in the parent's log, and while the device has unsealed edits of the moved rows.
- **Later parent members.** A person who joins the parent afterwards receives the parent's log, with the operations from before the bind. Their device drops the rows of the channel in the same way.

### Worked example

A vault holds project P with tasks T1 and T2 in the personal space. Device A is the anchor and device B is offline.

1. The anchor has applied A through sequence 5 and B through sequence 3. It sequences a child space entry that binds P into space S, with cutoffs A:5 and B:3.
2. Offline, B had sealed B:4, which renames T1, and B:5, which creates T3 under P. Both are personal operations past B's cutoff.
3. Every replica that settles the bind moves P, its sections and statuses, T1, and T2 into S. Their values through A:5 and B:3 are the base of S.
4. B:4 and B:5 reach the other replicas later, or were already applied and are rolled back. Either way their changes are skipped, because T1 moved and T3 resolves through P.
5. When B settles the bind, it captures T1 and T3 again. A's baseline restates P, its sections and statuses, T1, and T2 in S. After B applies it, B seals the rename and the new task with its writer of S.

A replica that met B:4 before the bind and one that met it after end with the same rows in the same spaces.

## Known gaps

These are limits of the current engine, not intended behavior. None of them places a row in two spaces.

- **A key created in two spaces.** The row stays in different spaces on different replicas until an admin resolves the recovery entry. There is no automatic resolution yet.
- **A bind of a superseded chain.** A dropped applied bind closes the whole bound space rather than only its scope. The space stays closed even if a later reselection brings the bind back.
- **No emitter.** While the bound space's anchor is not a sharer's device, no baseline seals, and changes of uncovered rows from other writers wait.
- **A delete around a handover.** A delete of a moved row, concurrent with the other emitter's restatement, may leave the row live on some replicas and deleted on others.
- **Merge state from a space the replica does not hold.** A base version or tombstone of an unknown space's writer fails the apply as corrupt. This cannot happen while base versions arrive only through a bind from the parent's log.
- **A bind that never settles.** A bind whose cutoffs name operations that never arrive keeps later row changes and local seals waiting.
- **A writer outside the bound space.** A device cannot seal a skipped change for a bound space it does not hold. For example, a project delete whose cascade reaches such a channel leaves the channel in place. No recovery entry is written yet for this case, or for a change under a void bind.
- **Held roots.** A void fresh bind cannot be retried with the same root. A copy or restored backup that carried a hold keeps the rows held until it releases them too.
- **Depth from local parents.** The four level limit follows the parent each replica recorded for a space, so it holds only where the parents are known.
