# Sync merge rules

**Status: Reference.** The sync engine implements these rules for every replicated domain. A test-only fixture domain covers the shapes that no production domain uses yet. [Sync](../../data/sync.md) owns delivery, writers, and table classes. [Sync engine decisions](../../architecture/decisions/sync-engine.md) gives the reasons behind the design.

## Model

- **Operation.** A signed, immutable record from one writer. Space, writer, and a sequence that is contiguous from 1 identify it. It carries a hybrid logical clock and a causal context: for every writer, the highest sequence its author had applied when sealing.
- **Field group.** The unit of merging inside a row: one column, or several columns that must change together. A write changes whole groups.
- **Version.** One writer's value of one group of one row. A replica keeps at most one version per writer per group.
- **Supersession.** A new version removes exactly the versions its causal context covers. The remaining versions of a group are mutually concurrent.
- **Winner.** The group's merge kind chooses the winner, and the domain table stores it. A domain may store an override derived from the row's winners, such as a null archive time for a managed working folder. The winner stays in merge state, and every replica derives the same override without sealing a repair.
- **Equal values.** Versions with equal value hashes are never a conflict. Sealing skips a group whose value equals its uncontested winner, except a group forced by a conflict resolution.
- **Causal readiness.** An operation applies only after its writer's previous operation and every operation its context depends on.
- **Validation.** Validation depends only on the operation's bytes and the current manifest, never on local state or arrival order. The manifest states which row keys each table accepts, and which tables no operation deletes from. An operation that breaks either rule is held as invalid.
- **Apply group.** Consecutive operations of one writer that apply in one transaction or not at all. See [Apply groups and chains](#apply-groups-and-chains).

### Manifest versioning

- An operation from a newer manifest version is held. An operation older than the manifest's minimum is invalid.
- A recorded version never changes, released or not. A new version may only add tables and groups, retire them, or loosen rules. So an operation valid under one version stays valid under later ones.
- A table or group that goes away is retired, never deleted or renumbered. The manifest keeps its id, its recorded shape, and the version that retired it. The id is never used again.
- An operation stamped before the retiring version must still match the retired shape. Every replica drops that part of it before anything else reads it: no row, merge state, conflict, or capture.
- An operation stamped at or after the retiring version that carries the retired part is invalid.
- The migration that drops a retired table also deletes the sync bookkeeping rows of its id. The engine treats rows of a table it does not know as corrupt.
- The minimum is never raised, and a recorded manifest fixture is never rewritten, to get a removal through. The minimum rises only in a planned release that requires every device to update.
- A group added to an existing table declares a default equal to its column defaults. Every replica fills that default into a create sealed before the group existed, so every replica holds the same value.

### Apply groups and chains

- Each operation of a group but the last says in its header that the group continues. A group also ends at its 64th operation or at 1 MiB of envelope bytes, whatever the header says. So every receiver forms the same groups.
- Nothing of a group applies until every operation of it is stored and ready. An excluded operation, or one past its writer's cutoff, ends the group before it.
- A chain is a run of one writer's operations that each say the next continues. No group of a chain applies until the whole chain is stored and closed. Its groups then apply in order.
- A chain closes at an operation that does not continue, at its 256th operation, or before an operation that is excluded, invalid, or past its writer's cutoff. A missing operation, or a hold for a newer format or manifest, keeps it open.
- On a receiver that can seal, repairs wait until the chain's last group has applied.
- Such a receiver starts one chain at a time. The chain whose last operation it stored first starts, and the lower writer id breaks a tie. The clock never decides, so a writer cannot keep another writer's chain waiting.

### Clock

The hybrid logical clock is 48 bits of Unix milliseconds and a 16-bit counter. A replica adopts remote clocks only up to one minute past its own time. The clock never decides what is superseded or kept, only which concurrent version is displayed.

Clocks are a tiebreak, not authorization, and never cause rejection. A paired writer that advances its clock wins concurrent ties until real time catches up. This is accepted because the writer already holds write authority, and refusing far-future clocks would strand an honest writer whose clock was once wrong.

## Merge kinds

| Kind | Winner among concurrent versions | Quick notes use |
| --- | --- | --- |
| Immutable | Set on create; concurrent creates keep the lowest `(clock, writer)` | `created_at`, checklist item note, Quick note reminder note and time |
| Register | Greatest `(clock, writer)` | Title, body, color, background, tag name, tag color, tag background, checklist item text and checked flag |
| Coupled register | Greatest `(priority, clock, writer)` over several columns that must stay consistent | Lifecycle: pinned, archived, and trash time, with priority trashed, then archived, then active |
| Max | Greatest value, then `(clock, writer)`; never a conflict | `updated_at` |
| Position | Greatest `(clock, writer)` over an order key; rows sort by `(order_key, id)` | Note, tag, and checklist item order |
| Reference | Greatest `(clock, writer)` over a row key that resolves through redirects | Note tag |
| Owned children | The parent group's value is a canonical list that replaces the child rows | Body text runs, note images, note recordings |
| Existence register | Greatest `(clock, writer)` over 1 (present) or 0 (removed) on a derived-key table | Project dependencies, tag links, custom field values |
| Tree | A reference into its own table and a position, each won as above, then deterministic [cycle and depth repair](#trees-and-acyclic-edge-sets) | Project tasks (parent, depth 1) |
| Acyclic edge set | Existence registers of a derived-key edge table; an edge that closes a cycle is severed | Project task dependencies |

### Creates and Immutable groups

- A Create leaves an Immutable group as it is when the row already holds a version the Create saw, or a version of the same writer. Its other groups merge as usual.
- A Create that saw no existing version is concurrent with it, whatever clock it claims, and competes for the lowest `(clock, writer)`.
- The group keeps the earliest Create of each writer. Only the kept Creates that saw no other kept Create hold versions.
- Only removals and forks drop a kept Create, and only past their cutoff. So the result does not depend on the order in which Creates and exclusions arrive.
- A kept Create counts as a creation of the row for exclusion, even when it holds no version. Row provenance names a creating device only while its writer holds a version of an Immutable group. So a device whose values were not kept is not shown as a creator.

### Other merge rules

- A multi-column CHECK always lives inside one coupled register, so every materialized winner satisfies it.
- There is no counter kind. Usage and statistics are rows keyed by device and bucket. One device writes each row, and `Max` merges it.
- A register is surfaced when people see its concurrent distinct versions as a conflict. Otherwise it resolves silently. Quick note title, body, images, and recordings are surfaced. Color, background, tag, lifecycle, order, tag names, tag colors, tag backgrounds, and checklist items are silent.
- A group is recoverable when edits to it that a deletion did not see are offered for recovery. Quick note title, body, images, recordings, color, background, tag, and lifecycle are recoverable. Order, timestamps, checklist items, and every tag group are not.

## Trees and acyclic edge sets

A tree table nests rows through a reference group into its own table and orders siblings with a position group. A move writes only the moved row's parent and order key.

- **Cycles.** Each row has one parent, so every cycle among winning parents is a simple loop. The loop breaks at the row whose winning parent version has the greatest `(clock, writer)`. Within one operation, the greater row key breaks a tie.
- **Depth.** Then every row deeper than the table's maximum depth is detached. The result equals repeatedly moving the deepest row to the root.
- **Detached rows.** A detached row materializes as a root and keeps its order key. A replica that can seal writes its parent as null. Replicas that cannot seal show the same tree, because detaching depends only on merge state.

A replicated move log is not used, because every replica would have to undo and replay moves in one total order.

An acyclic edge set is a derived-key table whose rows are directed edges between two rows of one table, such as dependencies.

- Edges count while they exist and both ends are shown. They are taken in ascending `(clock, writer)` of their winning existence version, then row key.
- An edge whose end already reaches its start through the edges taken before it is severed. It is hidden and surfaced as a conflict of its existence group until an edge of the cycle is removed.
- Severing seals nothing, so it undoes itself once the cycle is gone.
- Cycle search has a deterministic budget per weakly connected component: six times `m` times the square root of `m` edge visits for `m` edges. An acyclic component cannot reach it. Past the budget, an edge is kept only when the search proves it closes no cycle. The budget and visit order are part of the merge rule.

## Derived keys

A derived-key table keys each row by its natural identity, such as a membership's two ends. Every device derives the same key for the same row, and adding the row again works after a removal.

- The manifest names the key inputs. A change that writes every group of such a row is invalid unless its key equals the key derived from those values. A table with a fixed natural key, such as preferences, declares no inputs.
- The table has a hidden existence register instead of tombstones. A local insert or update writes 1, and a delete writes 0. The domain row is deleted while the winner is 0 and inserted again when it returns to 1.
- A local insert of a key the space already knows writes every group, immutable ones included. So the re-added row carries its new values.
- Immutable groups hold only the key inputs. So a derived-key table never redirects or repairs duplicates.
- A derived-key row whose existence winner is 0 counts as deleted for references to it.

A table with a composite primary key replicates under a key derived from the primary key columns, which form its immutable identity group. A reference in that group is never redirected. While its target is hidden as a duplicate or not live, the row is hidden instead.

## Order keys

Order keys are variable-length strings compared by bytes. A key can always be generated before, after, or between any two distinct keys. So moving a row writes only that row's key.

- Concurrent placement can give two rows equal keys. The row id then breaks the tie.
- A later local placement between two equal neighbors re-keys only the run of rows equal to the lower neighbor.
- When keys would exceed their length bound, the local command re-keys the whole group as an ordinary write.

Append-only timelines, such as Chat conversation items, take a key after the last row the writing device has seen and never move. Concurrent or offline posts can share a key or land before rows another device already read. So readers order by `(order_key, id)` and compare cursors with that same pair.

## Deletion and recovery

- **Tombstone.** A deletion is a tombstone that carries the causal context of its operation. The row is deleted from the domain table. Its key is never reused, and older operations never resurrect it.
- **Recovery entry.** The tombstoned row keeps its versions as retained state. A retained version of a recoverable group that no tombstone covers is an edit the deletion did not see. Such a row is a recovery entry, whether the edit arrived before or after the deletion.
- **Restore and discard.** Restoring creates a new row from the winning retained values. Both restoring and discarding seal a tombstone that covers every retained version, which closes the entry on every replica.
- **Hidden by cascade.** A live row is hidden when a chain of cascading references reaches a deleted root. A deleted root is a tombstoned row without a redirect, a removed derived-key row, or a severed edge. A reference cycle hides nothing on its own.
- **Key parent.** A table whose primary key is a cascading foreign key to another table declares that table as its key parent. Its row is hidden and recovered with the parent row of the same key.
- **Cascade repair.** Hiding is a pure function of merge state. A replica that can seal also tombstones each hidden row, with a cause that names its root. A hidden derived-key row stays live in merge state.
- **Space boundary.** A cascade stops at a space boundary. [Spaces and binds](spaces.md#seal-firewall) owns that rule.
- **Cause coverage.** A tombstone that names a cause covers what the cause's deletion covers. A cause must be a table connected to the row by references or key parents, or validation holds it.
- **Root coverage.** A row hidden by cascade is checked against its root's coverage. So a child edited concurrently with its parent's deletion is offered for recovery.
- **Recovery groups.** One entry offers a root with every descendant that holds an unseen edit. A row the user deleted is its own root, and so is a row whose cascade crossed in from another space. Restoring or discarding the entry closes the whole group.
- **Redirects.** A tombstone can redirect references to a row with a lower key. A reference to a tombstoned row follows the lowest redirect, or resolves to null when there is none. Redirects point only to lower keys, so chains terminate.

## Publication

- A table may declare a publication predicate over its own columns, such as a message that replicates once it is sent. Rows that fail it are drafts. They stay on the device that wrote them and are never captured. The write that first satisfies the predicate captures the row as a create with every group.
- Publication is monotonic. A local write that makes a published row fail the predicate again is refused. A merged winner that fails it is an invalid row, hidden like a row hidden by cascade.
- A child table may publish with its parent through an immutable cascading reference. Its rows are drafts while the parent is, are captured with every group when the parent publishes, and are hidden while the parent is hidden.
- A child may declare that a null reference publishes at once, as a row with no parent. The reference still cascades, never clears to null, so a deleted parent cannot publish its pending children.
- Replicated references to a predicate table from any other table are refused, since they could name a draft.
- Capture seeding seeds only rows that satisfy the predicate, or whose parent does.

## Refused rows

Apply never stops for one row. Three layers decide what happens to a row that the domain cannot hold, and each decides as early as it can.

- **Bytes.** Validation holds an operation whose values break a column rule. A required reference column is never null.
- **Merge state.** A row whose winners cannot stand is hidden, the same on every replica. A required reference that reaches no shown row hides its row, without a tombstone, until the target arrives. The rows that cascade from it follow.
- **Refusal.** A constraint or trigger can still fail, such as a rule that reads other rows or one a newer build added. It refuses the row alone. A refused write hides the row and its cascade. A refused delete keeps the row and hides nothing. Either way the operation stays applied, so a row refused on one replica never stops another.
- **Never-deleted tables.** Hiding a row of such a table leaves its domain row in place and seals no tombstone. A refused write keeps the row, like a refused delete. Only exclusion removes rows there, when a row exists only through a removed device.

Refusal changes no replicated state and seals nothing. A device-local list records it, and no merge rule reads that list. So merge state stays identical across replicas, and a domain row can differ between them only after a hostile operation.

- The difference ends when a valid write reaches the row. The exception is a row the domain never rewrites or deletes, such as an immutable revision, where a replica can keep a losing Create value.
- Any write that touches a refused row retries it, and each apply also retries a few of the oldest refused rows. A row that a retry writes brings its referrers back.

## Deletion holds

- A table may hold deletes for domain Undo. Domain code holds a local delete for at most 10 seconds, and sealing leaves it local until the lease ends.
- Undo inside the lease inserts the row again with its key, so no tombstone is sealed and no recovery entry appears. Undo after the lease refuses, because published keys are never reused.
- Rows that the delete removes by cascade share the lease and return with the parent. Restoring the parent with changed values but without its children seals the children's deletes at once.
- The lease may also hold rows that the deleting transaction inserts, such as the Calendar archive of a deleted event. Undo removes them again unpublished.
- A held change seals early whenever a remote operation or merge would write its row or its cascade. So merge state and the domain table never disagree.
- A snapshot bootstrap, a backup, or revoking the local writer ends every hold.

## References

- A reference column holds a row key of any replicated table, including its own table and tables listed after it. Register and immutable groups may declare several references, while the group's value merges as a whole.
- Each reference declares the delete action of its foreign key: clear to null or cascade. An immutable reference cascades, because clearing would change an immutable column.
- Tables are listed in dependency order. A table that needs another table's rows comes after it, except within one reference cycle, which is listed contiguously.
- Foreign keys are deferred while the engine applies, so a reference cycle materializes in one batch.
- Deleting a materialized row rematerializes the rows whose references named it, because the foreign key action clears or cascades them at once.

## Owned tables

- An owned table holds child rows whose ordered list is the value of one immutable, register, or coupled group of the owner. Real numbers never travel in replicated columns.
- Owned rows are keyed by owner and ordinal, numbered from zero without gaps. A nested owned table also keys by its parent row's ordinal, and its rows travel inside the parent row's value.
- An id column of an owned row is validated as unique only within one owner's value, so domain code must mint fresh ids. When two owners hold the same id, the second is a [refused row](#refused-rows).
- An owned row may name rows of other tables. While a target is missing or hidden, materialize skips the row and numbers the rest from zero. The row stays in the group value and returns with its target. Domain code that deletes such a target locally must renumber the remaining owned rows the same way.
- Foreign keys into an owned table come only from its owner, its own rows, or its nested tables.

## Materialize hooks

A domain may register a hook for a replicated table. The hook runs in the engine transaction after materialization and receives the keys of every changed row, deleted rows included. Its notices let the app refresh.

Hooks maintain hook columns and derived tables. A hook column is never captured, has no foreign key, and is excluded from codecs and summaries. Domain code keeps it current for local edits.

### Settling groups

A hook may also settle named register or coupled groups, for a winner that a static priority cannot rank. An example is an inherited value whose resolution is stricter than a concurrent explicit one.

- **Input.** The engine passes the hook every live row whose named group keeps several concurrent versions, with each version's value, clock, and writer, and the winner.
- **Output.** A returned value that differs from the winner is written to the domain row and captured as a local edit. The next seal publishes it causally after every version the hook saw.
- **References.** A settled reference must name a row that one of the versions names.
- **Determinism.** The decision depends only on the versions and on replicated rows. So devices that decide the same versions write the same value, and concurrent equal settles converge without a conflict.
- **Once per conflict.** A hook returns nothing while the winner satisfies its rule, so each device settles a decided conflict at most once.
- **Rank.** The settled value must rank, under the static priority, at least as high as every version it decided. Otherwise a clock-ranked register can settle back and forth between devices.
- **When.** A pass settles only when it could seal and no chain of apply groups is open.
- **Skips.** The pass skips devices that cannot seal and rows with a pending local capture. It reports values that break the group's rules or a domain constraint as invalid rows, so apply never fails on a settle.

## Unique values

Live rows whose winning values collide on a declared unique column set form a class. A unique set equal to the inputs of a derived key needs no resolution, since the key already makes it unique.

- Rows hidden by cascade, severing, removal, or publication never keep a class. So a hidden row cannot take a surviving row down with it.
- The remaining rows are taken in key order. A row that collides with a row already shown is hidden behind the lowest such row. So a table with several unique rules never hides a row behind a hidden one.
- References to a hidden duplicate resolve to its kept row.
- Hiding is a pure function of replicated state, so every replica shows the same rows whatever the arrival order.
- A replica that can seal also writes repair tombstones for hidden rows that redirect to the kept row. Concurrent repairs from several replicas are harmless.
- Classes form within one space, so the same value may stand in two spaces. A rule declared per space, such as Notes page names, keeps no vault-wide unique index, because that index would reveal a value of a space the person cannot see. The domain command refuses a duplicate only within the row's own space.

## Conflicts

A conflict is a surfaced group of a live row with two or more versions whose values differ, or the existence group of a [severed edge](#trees-and-acyclic-edge-sets). Every replica derives the same conflicts from its merge state.

Resolving writes the chosen value with a context that covers every alternative, even when the value is unchanged. So the resolution supersedes all of them and replicates like any edit. Keeping both keeps the displayed value and creates a new row from the alternative.

## Home spaces

Every replicated table declares a scope rule in the manifest summary. A table that does not stay personal also declares a write rule.

- **Scope roots.** A scope root row roots a shared space once `sync_scopes` records it. Scope roots are projects, Notes folders and pages, and Chat channels and conversations.
- **Other rows.** Any other row lives where its first set parent lives, trying its declared parents in order. A row whose parents are all unset lives in the personal space.
- **Parents.** A parent is a declared reference, the key parent, or the row that references this one, such as a channel for its conversation. A row that several rows claim in that last way is unresolved.
- **Tombstoned rows.** Walks read winning values from retained versions, so a tombstoned row keeps its home.
- **Unresolved walks.** A walk is unresolved, never shared, when it loops, passes a bounded number of rows, chains a self-nesting table such as blocks past its bound, or reaches a row without merge state.
- **Validation.** Manifest validation requires one rule per replicated table, parents that can be shared, a scope root or nesting bound on every parent cycle, and personal rules for device-owned tables.
- **Write rules.** A write rule names the capability a member needs and a stricter one for the root row. It also names author columns fixed at creation and append-only tables. Write rules take effect once spaces carry roles.

[Spaces and binds](spaces.md) specifies how homes gate sealing and applying, and how a bind moves rows between spaces.

## Authorization and exclusion

[Sync authority](../../data/sync/authority.md) owns the authorization log's format, roles, and bounds. This section states the pure rules every replica derives from the records it stores.

### Chain selection

Every authorization record that passes its intrinsic checks is kept in a content-addressed record store. Selection walks the tree of stored records whose rules hold at their parent. It keeps the effective entry of highest rank, compared in this order:

1. Kit handover count.
2. Anchor epoch.
3. Lowest epoch root hash.
4. Revision.
5. Lowest entry hash.

The result depends only on the stored set, never on arrival order or the delivering peer.

### Contests

Each epoch instance has the handovers out of it as candidates. An entry of the instance that revokes a candidate's signer or target objects to that candidate. The winner is the first that applies:

1. A candidate on the ancestry of the highest ranked kit handover.
2. A lone candidate with no objection.
3. A candidate that every other contestant yielded to. For objections, the instance's anchor must also have yielded to it.

Otherwise the instance freezes at the common ancestor of the candidates' parents. A provable fork of a writer that carries the instance's records also freezes it. While the instance is frozen, devices that an entry past the freeze removes are held: their operations are stored but not applied.

### Exclusion

A selected removal names a cutoff per writer of the removed device. Every replica but the removed device does these things with that writer's operations past the cutoff:

- It holds them as invalid.
- It removes the merge effects of those already applied.
- It restores the versions they superseded. A superseded version is not restored when its own operation is excluded, when its writer has a later version of the group, or when a remaining version saw it.

Operations of other writers stay applied, so an honest operation that saw an excluded one keeps its effects. Reselecting a chain without the removal reverts the exclusion.

- **Fork exclusion.** Two operations of one writer at one sequence with different hashes, both signed by its key, are fork evidence. Every replica but the writer's own device excludes both branches past the shared prefix in the same way. A fork leaves no late changes.
- **Displaced versions.** A member keeps superseded versions only while the superseding operation could still fall past a cutoff. The anchor keeps none. After a handover or a fork, the anchor seals again the current value of every live group an excluded operation wrote. So members that kept nothing converge with those that restored.

### Late changes

Excluded operations fold commutatively into one late change per row and removal. The late change takes the strongest kind (created, then deletion, then values) and the union of groups written. Each group takes the latest value by clock, then writer, then sequence.

- An operation that fails validation leaves no late change. An operation of a newer manifest stays, since an older version cannot judge it.
- A row that only the removed device created stays hidden until restored.
- A late create of a row that a still-counting operation also created acts as late values. It never hides the row, and a discard leaves the row as it is.

An admin decides each row through a `resolve late` entry. The first decision on a row stays.

Restoring seals, with the admin's own writer, the late values that no current version is newer than. Each late value counts at no later clock than the removal entry, since only the removed device signed it. The restore seals:

- A create of every group, for a row that only the removed device created or that no published state knows.
- A deletion, for a late deletion.
- Otherwise, ordinary writes without Immutable groups, unless they re-add a derived-key row.

A change that would fail validation on a peer is refused with nothing sealed, and the row stays listed for a discard. Discarding writes no values.

## Merge bases

**Status: Planned.** The engine keeps merge bases, but no shipped manifest names a group that uses them, so concurrent saved texts of one block stay a conflict. Merging stays off because the [text simulation](../../testing/README.md#focused-sync-behavior) finds a gap. After a fork exclusion, two devices can hold the same operations and different texts until the anchor publishes or the text is edited. No small sound fix for this is known.

A group whose concurrent versions merge as text needs the version they started from. The manifest names such groups, which are surfaced `Register` groups. When a later version covers a version of such a group, each device keeps the covered version, within bounds per row and per space. A version by a writer outside the space is never kept.

Devices evict, roll back, and move kept versions differently. So each device tracks what it lost: a per-writer frontier for evictions and a space floor for bulk losses such as a purge or a bind. A reader that may have lost a better base finds no base.

The base of two concurrent versions is the one write that both contexts cover and that saw every other such write. A settle hook receives it only while applying, and only when this device can show that no other device derives another base. Otherwise the conflict stays open. A base needs all of these:

- **Same input.** There are exactly two versions, neither covers the other, and both live in one space that is not suspended.
- **Complete history.** This device applies everything both contexts cover, every writer involved belongs to the space, and no writer is cut below the shared history.
- **Nothing lost.** The base's context covers the frontier and the floor.
- **One newest candidate.** Among the kept versions both contexts cover, one saw all others.
- **Pinned operations.** The base is by one of the two versions' writers, whose chains are pinned by hash. So a forking third writer cannot give two devices different bases.

The cost: edits by a third writer that the base did not see, even to other rows, leave the conflict open.

## Worked examples

Phone P and desktop A share a vault. A is the hub. Clocks are written as small integers.

### Concurrent title edit

1. Note N has title "Plan", version `(A, seq 4, clock 10)`.
2. Offline, P sets the title to "Plan draft" at clock 12. Its context covers A's seq 4, so P's version replaces it locally.
3. A sets the title to "Plan final" at clock 15, also covering only its own seq 4.
4. After exchange, both replicas hold two concurrent title versions. The winner is "Plan final" at clock 15. Title is surfaced, so both devices show a conflict listing both versions.
5. P keeps "Plan draft". The resolution covers both versions, replaces them everywhere, and the conflict disappears on every device.

If P had changed the color instead, the two writes touch different groups. Both apply and no conflict exists.

### Delete against edit

1. A permanently deletes note N. The tombstone's context covers every version A had seen.
2. Offline, P edits N's body. P had not seen the deletion, so the tombstone does not cover P's body version.
3. Both replicas compute the same result in either arrival order: N is gone, and it is a recovery entry that holds P's edit.
4. Either device restores it. A new note is created from the winning retained values, and a covering tombstone closes the entry on both devices.

Had A seen P's edit before the deletion, the tombstone would cover it and no recovery entry would exist.

### Duplicate tag name

1. Offline, A creates tag "Work" with id `t2`, and P creates tag "work" with id `t7`. Names compare case-insensitively.
2. After exchange, only `t2`, the lower id, is shown. Notes P tagged with `t7` resolve to `t2`, so every note keeps a "Work" tag.
3. A replica that can seal writes a tombstone for `t7` redirecting to `t2`. Concurrent repairs agree. The final state is one tag, `t2`, on both devices.

A rename of `t7` concurrent with the repair is discarded with the merged tag, because tag names are not recoverable.

### Concurrent reorder

1. Notes X, Y, and Z have keys `a0`, `a1`, `a2`.
2. Offline, A moves Z first at clock 20. P moves Z between X and Y at clock 21.
3. P's key wins, so every replica shows X, Z, Y. Order is silent, so no conflict appears.
4. If A had moved X and P had moved Y into the same slot, their keys could be equal. They sort by id, identically on every replica, and nothing else moves.

### Project subtask depth and dependency cycles

1. Tasks T, U, and V are top-level. Offline, A makes T a subtask of U, and P makes U a subtask of V. Each write is valid alone because tasks nest one level deep.
2. After exchange, T sits under U and U under V, which is two levels. The tree repair detaches the deepest task, T, to the root. Every replica shows U under V and T at the root.
3. Separately, A adds the dependency "T blocks U" and P adds "U blocks T". Each is a derived-key row with its own key. The later edge closes the cycle and is hidden, and Projects shows it as removed to break a cycle. Removing the other edge brings it back.

### Deleted status against move

A deletes status S while P, offline, moves task K into S. Statuses are only tombstoned with their project, so A's delete sets `deleted_at` in another group, and both writes apply. K stays in S. S is hidden from pickers and settings, but stays shown where K uses it.

### Revocation against widening

1. A removes agent T from channel C while P, offline, widens T's membership in C to full history.
2. Both writes touch the membership's access group. The merge ranks a removal above any widening, whatever the clocks say.
3. T ends removed on both devices. T's executing device then revokes T's active authorizations in C and stops its runs. Re-adding T is an edit made after seeing the removal, so it wins.

### Fork re-seal

1. Desktop A's disk is cloned to a second machine C, including the writer key. Both continue with writer W after its seq 30.
2. Two different seq 31 operations of W reach the hub, which stores both as fork evidence. Every replica but A and C excludes both branches past seq 30.
3. A and C each create a successor writer and re-seal their own operations past seq 30 under it, with their original clocks and causal contexts.
4. Every change from both machines survives and converges like concurrent edits. A copy destroyed before it re-seals loses its branch.

The re-seal is refused when another writer's operation already depends on an operation being replaced, because renaming it would change what that writer saw.

### Removal against offline edits

1. Phone P, offline, edits note N's title (seq 41) and then its body (seq 42). The anchor A has stored P's writer through seq 40, and desktop D has received seq 41 from P on the LAN.
2. An admin removes P. A sequences the removal with cutoff 40, its stored sequence for P's writer.
3. D excludes seq 41 and restores the title it superseded. Seq 42 later reaches D and is held as excluded. Both leave one late change for N with the title and body values.
4. The admin restores the late change. The restore seals the late title and body under the admin's writer, and the `resolve late` entry closes the late change everywhere. A discard would keep N's values from before seq 41.

### Late-created row

If P had created quick note Q past its cutoff, members that held Q hide it, and the others never knew it. Restoring the late change of kind created seals a create of every group, so Q reappears on every replica.

### Two admins removing each other

1. Admin desktops A and B both take the anchor from the same head, and each handover's epoch removes the other.
2. Every replica that holds both chains sees two candidates and freezes the log at that head. Neither removal applies, and both desktops are held.
3. B yields, naming A's handover. A's branch is then selected on every replica, and B's removal applies with its cutoff. Without a yield, the printed recovery kit decides.
