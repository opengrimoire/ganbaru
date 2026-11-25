# Spaces and binds

**Status: Reference.** These rules are implemented in the sync engine and covered by its tests and simulation. Nothing in the app creates a shared space yet, so every vault still replicates as one personal space. Merging inside a space is owned by [Sync merge rules](README.md); the reasons behind the design are in [Collaboration space decisions](../../architecture/decisions/collaboration-spaces.md).

## Model

- **Space.** A replication unit with its own writers, operation log, and authorization log. A vault has one personal space; a shared space hangs from one scope root row and records the space it was carved out of as its parent.
- **Home.** Every replicated row lives in exactly one space, recorded with its merge state. All spaces share the one vault database.
- **Writer.** A writer key belongs to one space. A device that holds several spaces has one writer in each.
- **Bind.** An entry of a space's authorization log that moves the rows under a scope root into another space. A child space entry also introduces the space by its charter digest; a scope bind entry names a space the replica already records.

## Home resolution

A row's home is resolved from the scope rules of the manifest, as described under [Home spaces](README.md#home-spaces): the walk follows the row's declared parents to the nearest scope root. An active root resolves to its space, a root whose bind has not settled resolves as pending, a row that reaches no root is personal, and a malformed walk is unresolved and never placed in a shared space.

## Seal firewall

A captured change seals into a space only when its row lives there. The seal resolves the home of every planned change twice, once with the resolver over merge state and once by a separate walk over the recorded homes and scope roots, both reading the values the seal is about to publish. A change seals when both agree on the space being sealed and the recorded home, if any, is that space.

- A change under a pending scope keeps its capture until the bind settles, so it never seals into the parent space.
- A change of another space keeps its capture for that space's seal.
- A change whose walks disagree, do not resolve, or would move its row across spaces is refused and reported.

Before anything is signed, the finished change list is checked once more with the separate walk alone, and a change that does not live in the sealed space aborts the seal.

## Containment

A replica applies an operation of a space only when every change stays in that space. A write or tombstone needs the row's recorded home to be the operation's space. A create needs any recorded home of its key to be that space, and its planned home, resolved with the operation's own values, to be that space as well. A write that names a new parent must leave the row in the space. A parent declared as "the row that references this one" allows one referrer, and the decision uses only what the operation's causal context saw, so it does not depend on arrival order.

An operation that breaks containment is held as invalid, and its writer's later operations wait behind it.

A create of a key whose recorded home is another space is a key collision, not a containment failure: the first applied creation keeps the row, and the losing creation is recorded and skipped while the rest of the operation applies. Later changes of that space to the key, or to rows whose planned walk passes it, are skipped when their writer made the recorded creation or their context covers it. A write with no such recorded creation stays invalid. The same holds when a bind moved the key's home under the operation's space: a key collision past the bind's cutoff is recorded and skipped, never held, so a creation cannot stop a writer of that space. Replicas that met the creations in different orders keep the row in different spaces, so each recorded collision is a recovery entry an admin resolves. A reseal past a removal cutoff drops the collisions of the removed operations with their other effects.

## Assets

A space reaches an asset while a row homed in the space, live or offered for recovery, retains a version that references exactly that asset (class, digest, content type, and size). Every retained version indexes its references, so a tombstone stops the reach and a bind carries it to the bound space with the row. The index records a fingerprint of the domains' asset rules and is rebuilt on the next engine write when the fingerprint differs; until then nothing is reachable, so a stale index fails closed. The hub serves an asset for a space only while the space reaches it.

## Superseded binds

When a chain reselection drops a bind that had already applied, the rows it moved stay in the bound space and the replica records the dropped bind as a recovery entry. The bound space, and every space carved out of it, is then closed: it seals nothing, applies operations without a local writer, refuses row restores, late change decisions, and fork re-seals, and is not served to other devices. Authorization records still exchange, so admins can resolve it.

## Binds

The anchor of a space sequences a bind with cutoffs: the applied sequence of every writer of the space at that moment. It refuses a bind whose root does not live in the space, whose child space charter does not match, whose space or root another bind already names, or whose space is four levels below the personal space.

Every replica settles a bind the same way, once it has applied the log's operations through the cutoffs:

1. Row changes it applied past the cutoffs are rolled back, so the bind is judged on the state at the cutoffs.
2. A bind whose root did not live in the space then, or whose charter does not match, is void and moves nothing.
3. Otherwise the scope becomes active and every row that resolves through the root is re-homed into the bound space. The versions those rows carry become base versions there: every version written in the bound space supersedes them.
4. The rolled back operations apply again against the settled homes.

### Baseline

A moved row whose bound space holds no creation by one of its writers is uncovered: a member without the parent's log has never received it. The device that anchors the parent sequenced the bind and applied the parent through its cutoffs, so it alone emits the baseline: its seals of the bound space first restate every live uncovered row as a Create with the winning value of each group, in manifest table order and bounded like any seal, until none remains. A Create of the bound space that restates the base exactly, carrying the base winner of every group the base holds and nothing else, supersedes the base versions of every group, immutable ones included, so the sharer's other devices end with the same versions and creator as a member that received the row only through the bound space. The base froze at the cutoffs on every replica that holds it, so all decide alike. Rules that apply:

- No device seals a change of an uncovered row, or one that names it, into the bound space before the baseline covers it. The capture stays, the local edit stays in the domain row, and it seals after the baseline, which it then supersedes.
- A row the emitting device may not write, or whose Create the write rules deny its writer (a row another person or an agent authored), is never restated. It stays uncovered for good: edits of it and changes that name it wait on every device, and the space builds no checkpoint while it does. This keeps authorship exact at the cost of leaving such content unshared.
- Any other Create of a moved row, such as one from a member who learned its key before the baseline, leaves the base versions of its immutable groups in place, so no writer takes over a row's creator or creation values; its other groups apply as a write would. Its creation covers the row, so the baseline skips it and the space builds no checkpoint while the base versions remain.
- A row moved already tombstoned is not restated, so deleted content does not reach new members; a published key is never created again, so a restore writes a new row that seals once the rows it names are restated. Only the emitter's restatements pass as Creates of uncovered rows.
- Assets follow the restated versions as any version's references do. Concurrent emitters, as around an anchor handover, restate the same values from the same cutoffs, so each Create matches the base and both are kept as concurrent Creates of one key.

Stopping sharing closes the space and leaves every row, restated or not, where it is.

After the bind, a change of the old space to a moved row is admitted as a base change through its writer's cutoff and skipped past it. A device whose own change was skipped captures the row again, and its next seal publishes the change in the bound space. An operation that changes a moved row although its header and context prove its writer had settled the bind is held as invalid. Row changes past a cutoff wait while a bind is pending, and operations of a bound space wait until a bind into it has applied.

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
- **Concurrent baselines.** Two emitters restating one row around an anchor handover follow the rules above, but no test exercises it yet.
- **A Create that races the baseline.** A writer that holds the key of a moved row before the baseline, which only a device holding the parent's log does since changes naming the row wait, and creates it in the bound space first keeps the baseline from restating that row. Replicas holding the base keep its immutable values while a member without the parent's log takes the Create's, so the two diverge on those values, and the space builds no checkpoint; nothing resolves it yet.
- **Merge state from a space the replica does not hold.** A base version or tombstone whose writer belongs to a space the replica does not record makes the apply fail with a corrupt state error. This cannot happen while every replica holds the parent space of each space it holds.
- **A bind that never settles.** A bind whose cutoffs name operations that never arrive keeps the row changes past its cutoffs waiting, and local seals behind them.
- **A writer outside the bound space.** A device whose skipped change belongs in a bound space it is not a member of keeps the capture and cannot seal it. A recovery entry for it, and for a change under a void bind, is not written yet.
- **Depth from local parents.** The four level limit follows the parent each replica recorded for a space, so it holds only where the parents are known.
