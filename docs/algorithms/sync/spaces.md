# Spaces and binds

**Status: Reference.** These rules are implemented in the sync engine and covered by its tests and simulation. The app founds shared spaces for Notes pages, projects, Chat channels, and Chat conversations, while every other row replicates in the personal space. Merging inside a space is owned by [Sync merge rules](README.md); the reasons behind the design are in [Collaboration space decisions](../../architecture/decisions/collaboration-spaces.md).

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
- A change under a root its device holds back keeps its capture until a bind of the root applies or the person releases it, see [Fresh roots](#fresh-roots).
- A change of another space keeps its capture for that space's seal, and a local deletion stays deleted until then instead of being written back from merge state, so a deletion that cascades across a space boundary reaches each space in either seal order.
- A cascaded deletion names as its cause only a deleted row of its own space, so no operation names a row of a space its members may not hold. A cascade never hides a row across a space boundary, so no replica repairs one: only the deleting device, which seals the tombstone in the row's own space, ends it, and a concurrent edit there is still offered for recovery.
- A change whose walks disagree, do not resolve, or would move its row across spaces is refused and reported.

Before anything is signed, the finished change list is checked once more with the separate walk alone, and a change that does not live in the sealed space aborts the seal.

## Containment

A replica applies an operation of a space only when every change stays in that space. A write or tombstone needs the row's recorded home to be the operation's space. A create needs any recorded home of its key to be that space, and its planned home, resolved with the operation's own values, to be that space as well. A write that names a new parent must leave the row in the space. A parent declared as "the row that references this one" allows one referrer, and the decision uses only what the operation's causal context saw, so it does not depend on arrival order.

An operation that breaks containment is held as invalid, and its writer's later operations wait behind it.

Containment never follows the parents of a row whose table can root a share, so such a row in a shared space keeps the parent its creator sealed. A replica shows that parent only when it lives in the same space, in the space's recorded parent while the parent's log binds the space, or in a space with the same owner; otherwise the reference shows as unavailable, so a share never files itself under a row of a space that never authorized it.

A create of a key whose recorded home is another space is a key collision, not a containment failure: the first applied creation keeps the row, and the losing creation is recorded and skipped while the rest of the operation applies. Later changes of that space to the key, or to rows whose planned walk passes it, are skipped when their writer made the recorded creation or their context covers it. A write with no such recorded creation stays invalid. The same holds when a bind moved the key's home under the operation's space: a key collision past the bind's cutoff is recorded and skipped, never held, so a creation cannot stop a writer of that space. Competing creations have a total order: the personal space wins over any shared space, so nobody moves a private row into a share by creating its key there; otherwise the lowest space id wins, then the writer and the sequence. A creation ranks by the space its writer sealed it into, and a bind changes where the creations of its log's space live, never their rank: a personal creation a bind moved into a shared space still wins over any other shared space, and its destination is the bound space. A creation a bind skips joins the creations of its space, so one by a writer that did not see the bind takes no row back out. Every creation an operation carries stays recorded, applied or skipped, until a removal excludes the operation, and the winner reads only those records, so replicas that hold the same logs and applied the same operations name the same winner. What a bind moved stays recorded through a removal of the creator. Apply, and the replay of what a bind rolled back, admit an operation through the same checks and report a row whose applied creation loses under the order, but do not move it yet: replicas that met the creations in different orders keep the row in different spaces, so each recorded collision is a recovery entry an admin resolves. A reseal past a removal cutoff drops the collisions of the removed operations with their other effects.

## Assets

A space reaches an asset while a row homed in the space, live or offered for recovery through a version a writer of that space sealed, and not excluded by the space's baseline, retains a version that references exactly that asset (class, digest, content type, and size). Every retained version indexes its references, so a tombstone stops the reach and a bind carries it to the bound space with the row. The index records a fingerprint of the domains' asset rules and is rebuilt on the next engine write when the fingerprint differs; until then nothing is reachable, so a stale index fails closed. The hub serves an asset for a space only while the space reaches it.

## Superseded binds

When a chain reselection drops a bind that had already applied, the rows it moved stay in the bound space and the replica records the dropped bind as a recovery entry. The bound space, and every space carved out of it, is then closed: it seals nothing, applies operations without a local writer, refuses row restores, late change decisions, and fork re-seals, and is not served to other devices. Authorization records still exchange, so admins can resolve it.

## Binds

The anchor of a space sequences a bind with cutoffs: the applied sequence of every writer of the space at that moment. It refuses a bind whose root neither lives in the space nor is a fresh root, whose child space charter does not match, whose space or root another bind already names, or whose space is four levels below the personal space. The founding device writes the child's signed charter to its writer folder before it proposes the bind, so a founding interrupted after the bind sequenced resumes from that charter, and one interrupted before it is dropped and founds again.

Every replica settles a bind the same way, once it has applied the log's operations through the cutoffs:

1. Row changes it applied past the cutoffs are rolled back, so the bind is judged on the state at the cutoffs.
2. A bind whose root did not live in the space then and is not a fresh root, or whose charter does not match, is void and moves nothing.
3. Otherwise the scope becomes active and every row that resolves through the root is re-homed into the bound space. The versions those rows carry become base versions there: every version written in the bound space supersedes them.
4. The rolled back operations apply again against the settled homes.

### Fresh roots

A private channel or direct conversation shared with chosen people binds into its child space before any of its rows seal into the parent. Its device holds the root from its creation (`Engine::hold_root`; the hold never replicates, but snapshot copies and Reset sync state keep it): every row that walks to it keeps its capture, so no seal of another space carries it. A child space bind whose root did not live in the space at its cutoffs is fresh when its root key, of the creator-bound form, commits to the person who owned the space at the bind's revision; the anchor also requires that it holds no row of the root in any space. That reads only the signed log, so every replica settles it alike, whether or not it ever saw the root. A fresh bind activates the scope and releases the hold, and the root's rows then seal into the bound space. A refused bind leaves the rows held until the person retries or releases them; a root released without a bind seals into the parent, and one deleted in the transaction that releases it seals nothing, neither its rows nor their deletion. The bind is public to the parent's members: they learn that a child exists under a fresh root, its scope kind, how many there are, and the revision that founded it, but the root key commits only to its creator, so the child's other people, its name, and its rows stay hidden. A keyed root digest would hide the kind and count too and is not built.

- A later Create of the root in the parent by a writer that saw the bind is held as invalid, and one by a writer that did not is skipped past its cutoff, on members of the bound space and on replicas outside it alike.
- In every shared space, a Create of a row of a table that roots scopes under a creator-bound key that does not commit to its writer's person is denied, so nobody creates a fresh root but its creator, in its own space or a sibling one. The rule reads only the change, so every replica judges it alike whatever logs it holds.
- Only the space's owner creates a row that roots a space, except under a creator-bound key of the writer's own person: the root the space's charter hangs it from, every root its log bound into a child space up to the operation's revision, and, in a space hung from a channel or a conversation, every channel and conversation. A Create is not judged against the authorship of the row it replaces, so without this rule a member could re-Create a shared page, channel, or conversation under its plain key and win the merge with a later clock, taking it out of its project. The rule reads the charter, the log's binds, and the owner at the operation's revision, so the order the replicas meet the operations in does not matter.

### Baseline

A moved row whose bound space holds no creation by one of its writers is uncovered: a member without the parent's log has never received it. The device of the sharer that anchors the bound space emits the baseline, so exactly one device does at a time and a handover moves the duty with the anchor: its seals of the bound space first restate every live uncovered row as a Create with the winning value of each group, in manifest table order and bounded like any seal, until none remains. A Create of the bound space that restates the base exactly, carrying the base winner of every group the base holds and nothing else, supersedes the base versions of every group, immutable ones included, so the sharer's other devices end with the same versions and creator as a member that received the row only through the bound space. The base froze at the cutoffs on every replica that holds it, so all decide alike. Rules that apply:

- Every replica that holds the base judges each uncovered row once, from the base, as restatable or excluded, and keeps the verdict. A row is excluded when its base creator is not the sharer (a row another person created), when the write rules deny its Create to the sharer's writer (a row in an agent's name), when its value is invalid, or when it names an excluded row. An excluded row is never restated, every change to it in the bound space is skipped as a key collision, and a checkpoint leaves it out, so the space stays joinable. Each excluded row is a recovery entry. Before founding a space, the sharer's device lists these rows by table, key, and reason and refuses the share when any exist.
- Only a writer of a device of the sharer supersedes a base, and only with an exact restatement of a row judged restatable, so no writer takes over another person's row or its creator.
- No device seals a change of an uncovered row, or one that names it, into the bound space before the baseline covers it. The capture stays, the local edit stays in the domain row, and it seals after the baseline, which it then supersedes. A replica holding the base also holds a received Create or write of an uncovered restatable row from any writer but the emitter until the baseline covers the row, so a Create that races the baseline enters afterwards as a concurrent Create, as it does on a member without the parent's log.
- A row deleted after the bind and before the baseline is not restated: the emitter seals its tombstone instead, and a member without the parent's log skips a tombstone of a row it never received from the sharer.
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

- **A key created in two spaces.** Replicas that met two creations of one key in different orders keep the row in different spaces until an admin resolves the recovery entry; there is no automatic resolution yet. Where the row of a losing replica lives is not judged again when a removal excludes the winning creation, and a replica that does not hold the log of a competing space does not count its creations.
- **A bind of a superseded chain.** A dropped applied bind closes the whole bound space rather than only its scope, and the space stays closed even if a later reselection brings the bind back, until an undo exists.
- **No emitter.** While the bound space's anchor is not a device of the sharer, no baseline seals, and changes of uncovered rows from other writers wait on replicas holding the base.
- **A delete around a handover.** A delete of a moved row sealed concurrently with the other emitter's restatement of it may leave the row live on some replicas and deleted on others.
- **Merge state from a space the replica does not hold.** A base version or tombstone whose writer belongs to a space the replica does not record makes the apply fail with a corrupt state error. This cannot happen while base versions reach a replica only through a bind it applied from the parent's log, which a member holding a space without its parent never receives.
- **A bind that never settles.** A bind whose cutoffs name operations that never arrive keeps the row changes past its cutoffs waiting, and local seals behind them.
- **A writer outside the bound space.** A device whose skipped change belongs in a bound space it is not a member of keeps the capture and cannot seal it, as when it deletes a project whose cascade reaches a channel space it does not hold, so members of that space keep the channel. A recovery entry for it, and for a change under a void bind, is not written yet.
- **Fresh roots off the anchor.** Founding stays on the owner's anchor device, so a fresh root held on another device has no path to its space yet, and a void fresh bind cannot be retried with the same root, since its space is taken. Releasing a hold is device-local: a copy, or a backup restored as a detached vault, that carried the hold keeps the root's rows held until it releases them too.
- **Depth from local parents.** The four level limit follows the parent each replica recorded for a space, so it holds only where the parents are known.
