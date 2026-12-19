# Sync merge rules

**Status: Reference.** The sync engine implements these rules for every replicated domain. A test-only fixture domain covers the shapes that no production domain uses yet. [Sync](../../data/sync.md) owns delivery, writers, and table classes. [Sync engine decisions](../../architecture/decisions/sync-engine.md) gives the reasons behind the design.

## Model

- **Operation.** A signed, immutable record from one writer. Space, writer, and a sequence that is contiguous from 1 identify it. It carries a hybrid logical clock and a causal context: for every writer, the highest sequence its author had applied when sealing.
- **Field group.** The unit of merging inside a row: one column, or several columns that must change together. A write changes whole groups.
- **Version.** One writer's value of one group of one row. A replica keeps at most one version per writer per group.
- **Supersession.** A new version removes exactly the versions its causal context covers. The remaining versions of a group are mutually concurrent.
- **Winner.** The group's merge kind chooses the winner, and the domain table stores it. A domain may override it with a value derived from the row's winners: for example, a managed working folder always stores a null archive time. An override changes only the stored row. The winner stays in merge state, and every replica derives the same override without sealing a repair.
- **Equal values.** Versions with equal value hashes are never a conflict. Sealing skips a captured group whose value hashes to its uncontested winner. A group forced by a conflict resolution is always written.
- **Causal readiness.** An operation applies only after its writer's previous operation and every operation its context depends on.
- **Validation.** Validation depends only on the operation's bytes and the current manifest, never on local state or arrival order. The manifest states what each table's key CHECK accepts, so an operation of any action whose row key the schema refuses is held as invalid. The manifest also marks the tables that no operation deletes from: singletons and archive-only Chat rows, closed over their cascade parents. A tombstone of such a table is held as invalid too.
- **Apply group.** Consecutive operations of one writer that apply in one transaction or not at all, because their changes only hold together. See [Apply groups and chains](#apply-groups-and-chains).

### Manifest versioning

- An operation from a newer manifest version is held. An operation older than the manifest's minimum is invalid.
- A recorded version never changes, released or not. A new version may only add tables and groups, retire them, or loosen rules. So an operation valid under one version stays valid under later ones.
- A table or group that goes away is retired, never deleted or renumbered. The manifest keeps its id, its recorded shape, and the version that retired it. The id is never used again.
- An operation stamped before the retiring version must still match the retired shape. Every replica drops that part of it before anything else reads it: no row, merge state, conflict, or capture.
- An operation stamped at or after the retiring version that carries the retired part is invalid.
- The migration that drops a retired table also deletes the sync bookkeeping rows of its id. The engine treats rows of a table it does not know as corrupt.
- The minimum is never raised to get a removal through. It rises only in a planned release that requires every device to update.
- A group added to an existing table declares a default equal to its column defaults. Before validating, every replica fills that default into a create sealed before the group existed. So the create still writes every group, and every replica holds the same value.

### Apply groups and chains

- Each operation of a group but the last says in its header that the group continues.
- A group ends at an operation that does not continue, at its 64th operation, or at the operation whose envelope bytes reach 1 MiB, whatever the header says. So every receiver forms the same groups from the same operations.
- Nothing of a group applies until every operation of it is stored and ready. An operation the selected state excludes, or one past its writer's cutoff, ends the group before it.
- A chain is a run of one writer's operations that each say the next continues. The bounds cut a chain into several groups. No group of a chain applies until the whole chain is stored and closed. Its groups then apply in order.
- A chain closes at an operation that does not continue and at its 256th operation. It also closes before an operation past its writer's cutoff, an excluded operation, or an operation held as invalid. The cutoff closes it even when nothing past the cutoff is stored. A missing operation, or a hold for a newer format or manifest, keeps it open.
- On a receiver that can seal, every repair waits between two groups of a chain. After the last group, the receiver repairs the rows the chain touched, at most 4,096 per transaction together with the rows that reference them.
- A receiver that can seal starts one chain at a time, each once the rows the previous chain deferred are repaired. Of the chains that could start, the one whose last operation the receiver stored first starts, and the lower writer id breaks a tie. The clock never decides, so a writer cannot keep another writer's chain waiting.

### Clock

The hybrid logical clock is 48 bits of Unix milliseconds and a 16-bit counter. A replica adopts remote clocks only up to one minute past its own time. The clock never decides what is superseded or kept, only which concurrent version is displayed.

Clocks are a tiebreak, not authorization, and never cause rejection. A paired writer that advances its clock wins concurrent ties until real time catches up. This is accepted: the writer already holds write authority, its operations are signed and attributable, its device can be revoked, and merges stay deterministic. Refusing far-future clocks at the hub would strand honest writers whose clock was once wrong, because no later operation of the writer can pass a refused one.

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
- Such a group keeps the earliest Create of each writer, either as a version or held back with its value. It holds as versions exactly the kept Creates that saw no other kept Create.
- Anchor marks never drop a held Create. Removals and forks drop only kept Creates past their cutoff. So the group ends the same whatever order Creates and exclusions arrive in, and its writers bound its held values.
- This does not fix the first value against every writer. A Create that saw no existing version is concurrent with it, whatever clock it claims, and competes for the lowest `(clock, writer)`.
- Such a Create still counts as a creation of the row for exclusion. Row provenance names its device only while its writer holds a version of one of those Immutable groups. So a device whose values were not kept is not shown as a creator.

### Other merge rules

- A multi-column CHECK always lives inside one coupled register, so every materialized winner satisfies it.
- There is no counter kind. Usage and statistics are rows keyed by device and bucket. One device writes each row, and `Max` merges it, so concurrent increments never meet in one version.
- A register is surfaced when people see its concurrent distinct versions as a conflict. Otherwise it resolves silently. Quick note title, body, images, and recordings are surfaced. Color, background, tag, lifecycle, order, tag names, tag colors, tag backgrounds, and checklist items are silent.
- A group is recoverable when edits to it that a deletion did not see are offered for recovery. Quick note title, body, images, recordings, color, background, tag, and lifecycle are recoverable. Order, timestamps, checklist items, and every tag group are not.

## Trees and acyclic edge sets

A tree table nests rows through a reference group into its own table and orders siblings with a position group. A move writes only the moved row's parent and order key.

- **Cycles.** Each row has one parent, so every cycle among winning parents is a simple loop. The loop breaks at the row whose winning parent version has the greatest `(clock, writer)`. Within one operation, the greater row key breaks a tie.
- **Depth.** Then every row deeper than the table's maximum depth is detached. The result equals repeatedly moving the deepest row to the root.
- **Detached rows.** A detached row materializes as a root and keeps its order key. A replica that can seal writes its parent as null. Detaching depends only on merge state, so replicas that cannot seal show the same tree.

A replicated move log is not used, because every replica would have to undo and replay moves in one total order.

An acyclic edge set is a derived-key table whose rows are directed edges between two rows of one table, such as dependencies.

- Edges count while they exist and both ends are shown. They are taken in ascending `(clock, writer)` of their winning existence version, then row key.
- An edge whose end already reaches its start through the edges taken before it is severed. It is hidden and surfaced as a conflict of its existence group until an edge of the cycle is removed.
- Severing seals nothing, so it undoes itself once the cycle is gone.
- Cycle search has a deterministic budget per weakly connected component of the counted edges, severed ones included. A component of `m` edges gets six times `m` times the square root of `m` edge visits. An acyclic component cannot reach this budget.
- Past the budget, an edge of that component is kept only when the search levels prove it closes no cycle. Otherwise it is severed. So edge after edge closing one long path cannot make severing quadratic, and spending the budget affects only rows connected to those edges.
- The budget and visit order are part of the merge rule. The manifest summary carries the budget.

## Derived keys

A derived-key table keys each row by its natural identity, such as a membership's two ends. Every device derives the same key for the same row, and adding the row again works after a removal.

- The manifest names the key prefix and the input columns in derivation order. A change that writes every group of such a row is invalid unless its key equals the key derived from those values.
- A table keyed by a fixed natural key, such as preferences, declares no prefix and no inputs.
- The table has a hidden existence register instead of tombstones. A local insert or update writes 1, and a delete writes 0. The domain row is deleted while the winner is 0 and inserted again when it returns to 1.
- A local insert of a key the space already knows writes every group, immutable ones included. So the re-added row carries its new values.
- Immutable groups hold only the key column and key inputs, and manifest validation enforces this. So the re-create guard does not apply, and a derived-key table never redirects or repairs duplicates.
- A derived-key row whose existence winner is 0 counts as deleted for references to it.

A table with a composite primary key replicates under a `sync_key` text column derived from the primary key columns. Those columns form its required immutable identity group. A reference in that identity group is never redirected. While its target is hidden as a duplicate or not live, the row is hidden instead.

## Order keys

Order keys are variable-length base62 strings compared by bytes. The first character encodes the length of an integer part. An optional fraction follows that never ends in `0`. A key can always be generated before, after, or between any two distinct keys without changing other rows. Moving a row writes only that row's key.

- Concurrent placement can give two rows equal keys. The row id then breaks the tie.
- A later local placement between two equal neighbors re-keys only the run of rows equal to the lower neighbor.
- When keys would exceed their length bound, the local command re-keys the whole group as an ordinary write.

Append-only timelines, such as Chat conversation items, take a key after the last row the writing device has seen and never move. Concurrent or offline posts can share a key or land before rows another device already read. So readers order by `(order_key, id)` and compare cursors with that same pair.

## Deletion and recovery

- **Tombstone.** A deletion is a tombstone that carries the causal context of its operation. The tombstoned row is deleted from the domain table. Its key is never reused, and older operations never resurrect it.
- **Recovery entry.** The tombstoned row keeps its versions as retained state. A retained version of a recoverable group that no tombstone's context covers is an edit the deletion did not see. Such a row is a recovery entry, whether the edit arrived before or after the deletion.
- **Restore and discard.** Restoring creates a new row from the winning retained values. Restoring and discarding both seal a tombstone whose context covers every retained version. This closes the entry on every replica.
- **Hidden by cascade.** A live row is hidden by cascade when a cascading reference reaches a deleted root, followed through cascading references of other live rows. A deleted root is a tombstoned row without a redirect, a removed derived-key row, or a severed edge. A reference cycle hides nothing on its own.
- **Key parent.** A table whose primary key is a cascading foreign key to an earlier table declares that table as its key parent. Its row is hidden and recovered with the parent row of the same key, as through a cascading reference.
- **Cascade repair.** Hiding is a pure function of merge state. A replica that can seal also tombstones each hidden row with a cause that names its root. A hidden derived-key row stays live in merge state.
- **Space boundary.** A cascade stops at a space boundary. [Spaces and binds](spaces.md#seal-firewall) owns that rule.
- **Cause coverage.** A tombstone that names a cause covers what the cause's deletion covers, because a later repair may have seen edits the user's deletion did not. A cause must be a table in the row's reference component: the tables connected by references of any delete action, owned references, and key parents. Validation holds any other cause.
- **Root coverage.** A row hidden by cascade is checked against its root's coverage. So a child edited concurrently with its parent's deletion is offered for recovery.
- **Recovery groups.** A row the user deleted is its own root. A row deleted or hidden by cascade belongs to the root its cause or its cascade reaches. A row whose cascade crossed into its space from another space is its own root there. One entry offers the root with every descendant that holds an unseen edit. Restoring or discarding it closes the whole group.
- **Redirects.** A tombstone can redirect references to a row with a lower key. A reference to a tombstoned row follows the lowest redirect among its tombstones, or resolves to null when there is none. Redirects always point to lower keys, so chains terminate.

## Publication

- A table may declare a publication predicate over its own columns, such as a message that replicates once it is sent. Rows that fail it are drafts. They stay on the device that wrote them and are never captured. The write that first satisfies the predicate captures the row as a create with every group.
- Publication is monotonic. A guard refuses a local write that makes a published row fail the predicate again. A merged winner that fails it is an invalid row, hidden like a row hidden by cascade.
- A child table may publish with a predicate table through an immutable cascading reference. Its rows follow the parent: they are drafts while the parent is, captured with every group when the parent publishes, and hidden while the parent is.
- A child may declare that a null reference publishes at once, as a row with no parent. Its column is then nullable, and `NOT NULL` otherwise.
- The reference still cascades, never `ON DELETE SET NULL`. Clearing it would publish a deleted parent's pending children through a foreign key action, and a receiver's merged reference could disagree with the local one.
- Replicated references to a predicate table from any other table are refused, since they could name a draft.
- Capture seeding treats existing rows the same way. Only rows that satisfy the predicate, or whose parent does, are seeded.

## Refused rows

Apply never stops for one row. Three layers decide what happens to a row that the domain cannot hold, and each decides as early as it can. Never-deleted tables narrow what the last two layers may do.

- **Bytes.** Validation holds an operation whose values break a column rule. A required reference column is never null.
- **Merge state.** A row whose winners cannot stand is hidden as a pure function of merge state, the same on every replica. A required reference that reaches no shown row hides its row, without a tombstone, until the target arrives. The rows that cascade from it follow.
- **Refusal.** A constraint or aborting trigger can still fail, such as a rule that reads other rows or one a newer build added. It refuses the row alone. A refused write hides the row and the rows that cascade from it. A refused delete keeps the row as it is and hides nothing. Either way the operation stays applied, so a row refused on one replica never stops another.
- **Never-deleted tables.** Hiding a row of such a table leaves its domain row in place and seals no repair tombstone. A refused write of a row the domain holds keeps the row, like a refused delete. Only exclusion still removes rows there, when a row exists only through a removed device. A late create of a row that a still-counting operation also created leaves the row in place, whether the late change is undecided or discarded. A hidden row kept this way counts as settled, so later passes do not plan it again.

Refusal changes no replicated state and seals nothing. The device-local `sync_refused_rows` lists it. Duplicate keepers, tree detachment, severed edges, and repairs never read that list. So merge state stays identical across replicas, and a domain row can differ between them only after a hostile operation.

- The difference ends when a valid write reaches the row. The exception is a row the domain neither rewrites nor deletes, such as an immutable revision.
- For such a row, a Create that saw no version competes for the minimum, as in [Creates and Immutable groups](#creates-and-immutable-groups). The replica that already holds the losing value keeps it and lists it `kept`. The replica that inserted the winner lists nothing. No later write changes either. Honest devices do not reach this, because concurrent Creates of a key carry equal values.
- A `kept` row also keeps its unique values, which merge state no longer counts. A row that claims one is refused wherever the kept row stayed and shows wherever it did not, whichever arrived first. Retries do not change that until a write moves the claim to another value.
- Any write that touches a refused row retries it. Each apply also retries the 16 refused rows it tried least recently. A row that a retry writes brings its referrers back.

## Deletion holds

- A table may hold deletes for domain Undo. Domain code holds a local delete in the transaction that deletes the row, for at most 10 seconds. Sealing leaves the delete local until the lease ends.
- Undo inside the lease checks that the hold still exists, then inserts the row again with its key. The capture becomes an ordinary write, so no tombstone is sealed and no recovery entry appears.
- Undo after the lease refuses, because the delete may already be sealed and published keys are never reused.
- Published rows that the delete removes through `ON DELETE CASCADE` share the lease, at any depth and in derived-key tables too. Undo checks the hold of the rows it deleted and inserts them again with their children. So no tombstone or existence removal is sealed for any of them. Expiry seals the whole set, and the children's tombstones name their cause.
- Restoring the parent with changed values but without its children seals the children's deletes at once. Otherwise, materializing the parent would bring them back. A parent restored unchanged seals nothing, so its children's deletes stay held until the lease ends.
- The same lease may also hold rows that the deleting transaction inserts in tables that hold deletes, with their cascading children. An example is the Calendar archive of a deleted event. Undo removes them again, so nothing about them is published. Expiry seals each as one create.
- A held insert seals early in the same cases as a held delete, and also when a constraint over its table must read it.
- A held delete seals early whenever a remote operation or a merge would write its row or a row that cascades with it. So merge state and the domain table never disagree.
- Quiescing before a snapshot bootstrap or backup ends every hold. Revoking the local writer also ends every hold.

## References

- A reference column holds a row key of any replicated table, including its own table and tables listed after it.
- A reference group holds one such column. Register and immutable groups may also declare several. Each resolves like a reference group, while the group's value merges as a whole.
- Each reference declares the delete action of its foreign key: clear to null or cascade. An immutable reference cascades, because clearing would change an immutable column. A row whose cascading reference no longer resolves is hidden by cascade, as described in [Deletion and recovery](#deletion-and-recovery).
- Tables are listed in dependency order. A table that needs another table's rows comes after it. A need is a reference, an owned child's foreign key, or a trigger visible to the applier that reads the rows. The exception is two tables in one strongly connected component, which is listed contiguously.
- Foreign keys are deferred while the engine applies, so a reference cycle materializes within its component in one batch. Owned and applier-visible dependencies read rows statement by statement, so they never lie on a cycle.
- Deleting a materialized row rematerializes the rows in every table whose references named it, because the foreign key action clears or cascades them at once.

## Owned tables

- An owned table holds child rows whose ordered list is the value of one immutable, register, or coupled group of the owner. A domain may keep its own codec for the list. Otherwise the generic codec encodes each row's declared typed columns in order. Real numbers never travel in replicated columns.
- Owned rows are keyed by owner and ordinal. Materialize writes ordinals from zero without gaps, and rewrites a stored list whose ordinals have gaps.
- A nested owned table keys its rows by owner, parent row ordinal, and its own ordinal. Its rows travel inside their parent row's value, so they follow the parent row when the list reorders.
- An id column of an owned row is a unique data column, reinserted unchanged. Uniqueness is validated within one owner's value only, so domain code must mint fresh ids. When two owners hold the same id, the second is a [refused row](#refused-rows).
- An owned row may name rows of other tables. While a target is missing, deleted, or hidden, materialize skips the row with its nested rows and numbers the rest from zero. The row stays in the group value and returns with its target. Domain code that deletes such a target locally numbers the remaining owned rows from zero again, as materialize writes them.
- Foreign keys into an owned table come only from its owner, its own rows, or its nested tables.

## Materialize hooks

A domain may register a hook for a replicated table. The hook runs in the engine transaction after materialization. It receives the keys of every changed row of that table, deleted rows included, and a change sink. Apply and seal reports return the sink's notices so the app can refresh.

Hooks maintain hook columns and derived tables. A hook column is never captured, has no foreign key, is nullable or has a default, and is excluded from codecs and summaries. Domain code keeps it current for local edits.

### Settling groups

A hook may also settle named register or coupled groups, for a winner that a static priority cannot rank. An example is an inherited value whose resolution is stricter than a concurrent explicit one. Settled groups have no owned tables or duplicate-repaired columns.

- **Input.** Before the hooks run, the engine passes the hook every live row the pass decided whose named group keeps several concurrent versions. For each row it passes the versions with their values, clocks, and writers, and the winner. Elided values are read back.
- **Output.** A returned value that differs from the winner is written to the domain row and captured as a local edit. The next seal publishes it causally after every version the hook saw. The hook never writes itself.
- **References.** A settled reference column must name a row that one of the versions names. It is written resolved, as a winner's would be, so a row hidden since then resolves to null.
- **Determinism.** The decision depends only on the versions and on replicated rows. So every device that decides the same versions writes the same value, and concurrent equal settles converge without a conflict. Deciding them again writes nothing, since a value equal to the winner is never written.
- **Once per conflict.** A hook returns nothing while the winner satisfies its rule, so each device settles a decided conflict at most once.
- **Rank.** The settled value must rank, under the static priority, at least as high as every version it decided. So a concurrent settle or edit cannot reverse it, and a group that holds only settled values never needs another settle. A rule that reads device-local state, or settles on a value the priority ranks lower, lets devices with different rows write different values. A clock-ranked register can then settle back and forth.
- **When.** A pass settles only when its call could seal the capture and no chain of apply groups is open. So the last pass of a chain settles on the state the whole chain leaves.
- **Skips.** The pass skips devices that cannot seal, devices whose connection guards the table, and rows with a pending local capture. It also skips values that break the group's rules or a constraint of the domain table, and reports them as invalid rows. So apply never fails on a settle. A crash before the seal leaves the capture for the next seal.

## Unique values

A unique column set equal to the non-empty inputs of a derived key needs no resolution, because the row key already makes those values unique. Live rows whose winning values collide on any other declared unique column set form a class.

- Rows hidden by cascade, severing, removal, or publication never keep a class. So a deleted or hidden row cannot take a surviving row down with it.
- The remaining rows are taken in key order. A row that collides under any rule with a row already shown is hidden behind the lowest such row. Every other row is shown. So a table with several unique rules never hides a row behind a hidden one.
- References to a hidden duplicate resolve to its kept row.
- Rows hidden for other reasons can depend on the duplicates. So the choice repeats until they settle, and falls back to ignoring them after a fixed number of rounds.
- Hiding is a pure function of replicated state, so every replica shows the same rows whatever the arrival order.
- A replica that can seal also writes repair tombstones for hidden rows that redirect to the kept row. Concurrent repairs from several replicas are harmless.
- Classes form within one space, so the same value may stand in two spaces.
- A rule the schema can hold vault-wide keeps a unique index. While materialization swaps values between rows, a value moves aside under a placeholder, so the index never fails mid-batch.
- A rule declared per space, such as Notes page names, keeps a plain index instead. A vault-wide index would refuse or reveal a value of a space the person cannot see. The domain command refuses a duplicate only within the row's own space.

## Conflicts

A conflict is a surfaced group of a live row with two or more versions whose values differ, or the existence group of a [severed edge](#trees-and-acyclic-edge-sets). Every replica derives the same conflicts from its merge state.

Resolving writes the chosen value with a context that covers every alternative, even when the value is unchanged. So the resolution supersedes all of them and replicates like any edit. Keeping both keeps the displayed value and creates a new row from the alternative.

## Home spaces

Every replicated table declares a scope rule in the manifest summary. A table that does not stay personal also declares a write rule.

- **Scope roots.** A scope root row roots a shared space once `sync_scopes` records it. Scope roots are projects, Notes folders and pages, and Chat channels and conversations.
- **Other rows.** Any other row lives where its first set parent lives, trying its declared parents in order. A row whose parents are all unset lives in the personal space.
- **Parents.** A parent is a declared reference, the key parent, or the row that references this one, such as a channel for its conversation. At most one row may claim a row in that last way. A row that several rows claim is unresolved rather than placed by any of them.
- **Tombstoned rows.** Walks read winning values from retained versions, so a tombstoned row keeps its home.
- **Unresolved walks.** A walk is unresolved, never shared, when it loops, passes a bounded number of rows, or reaches a row without merge state. A walk that chains a self-nesting table, such as blocks, deeper than its bound is unresolved too.
- **Validation.** Manifest validation requires one rule per replicated table and parents that are declared references into tables that can be shared. It also requires a scope root or nesting bound on every parent cycle, a single table per scope kind, and personal rules for device-owned tables.
- **Write rules.** A write rule names the capability a member needs and a stricter one for the root row. It also names author columns fixed at creation and append-only tables. Write rules take effect once spaces carry roles.

[Spaces and binds](spaces.md) specifies how homes gate sealing and applying, and how a bind moves rows between spaces.

## Authorization and exclusion

[Sync](../../data/sync.md#writers) owns the authorization log's format, roles, and bounds. This section states the pure rules every replica derives from the records it stores.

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

Operations of other writers stay applied, so an honest operation that saw an excluded one keeps its effects. Reselecting a chain without the removal classifies the operations again and reverts the exclusion.

- **Fork exclusion.** Two operations of one writer at one sequence with different hashes, both signed by its key, are fork evidence. Every replica but the writer's own device excludes both branches past the shared prefix in the same way. A fork leaves no late changes.
- **Displaced versions.** A member keeps the versions an operation superseded while the operation's writer belongs to neither the anchor nor the local device, and the anchor has not confirmed storing the operation. Only such an operation can still fall past a cutoff. The anchor keeps none. After a handover or a fork, the anchor seals again the current value of every live group an excluded operation wrote. So members that kept nothing converge with those that restored.

### Late changes

Excluded operations fold commutatively into one late change per row and removal. The late change takes the strongest kind (created, then deletion, then values) and the union of groups written. Each group takes the latest value by clock, then writer, then sequence.

- An operation that fails validation leaves no late change, whenever a replica learns of the removal. An operation of a newer manifest stays, since an older version cannot judge it.
- A row that only the removed device created stays hidden until restored.
- A late create of a row that a still-counting operation also created acts as late values. It never hides the row, the listing shows it as values, and a discard leaves the row as it is.
- The stored kind stays as folded. The reading above follows the replica's kept creations, so it does not depend on arrival order.

An admin decides each row through a `resolve late` entry. The first decision on a row stays.

Restoring first seals, with the admin's own writer, the late values that no current version is newer than. Each late value counts at no later clock than the operation that carries the removal entry, since only the removed device signed it. The restore seals:

- A create of every group, for a row that only the removed device created or that no published state knows.
- A deletion, for a late deletion.
- Otherwise, ordinary writes without Immutable groups, unless they re-add a derived-key row.

A change that would fail validation on a peer is refused with nothing sealed, and the row stays listed for a discard. Discarding writes no values.

## Merge bases

**Status: Planned.** The engine has retained bases, their frontier and floor, base derivation, and the base in the settle input. No shipped manifest names a group that keeps bases, so concurrent saved texts of one block stay a conflict. Merging stays off because the [text simulation](../../testing/README.md#focused-sync-behavior) reaches a gap. In some schedules, a fork exclusion leaves two devices with the same operations and different texts, until the anchor publishes or the text is edited. [Fork exclusion](../../data/sync.md) has the same window without merging. No small sound fix for this window is known.

A group whose concurrent versions merge as text needs the version they started from. The manifest names such groups, which are surfaced `Register` groups. When apply drops a version of such a group because a later one covers it, each device keeps the version with its value. This includes a version applied again after a newer one that saw it. A version by a writer outside the space is never kept, so the history a row had before a bind is no one's merge base in the bound space.

- **Bounds.** A row and group keeps its 8 most recently kept versions. A space keeps 4 MiB, and each version is charged 512 bytes besides its value. The oldest kept versions are evicted first, in the order this device kept them rather than by clock, so a clock far ahead cannot pin versions. Each eviction advances the row and group's frontier for that writer.
- **Frontier.** Devices can evict different versions, so a kept set alone does not decide a base. A reader compares the frontier with the causal contexts it merges. It finds no base when an evicted version could have been a better one.
- **Rollback.** Removing a writer's effects removes its kept versions past the cut and leaves the frontier, which can only make a reader find no base. Lowering the frontier would let the device take an older version as the base of versions that saw an evicted one, while a device that still applies the writer takes the newer base. A bind clears both for every row it moves.
- **Floor.** Some events remove kept versions together with the frontier that would record them. Then the space's floor rises to everything stored of every writer. These events are a row dropped as an orphan, a purge, and a move by a bind, which raises the floor of both spaces. An operation applied with a change skipped raises the floor to that operation. Versions at or below the floor count as evicted for every row of the space. Rows find a base again once their edits start from a version that saw past the floor.

The meet of two concurrent versions is what both of their contexts cover. Their base is the one write of the group in the meet that saw every other such write. A settle hook receives the base with each version's sequence and context. It receives it only while applying, and only if this device can show that no other device derives another base. Otherwise it finds none, which leaves the conflict open. A base needs all of these:

- **Same input.** There are exactly two versions, both contexts are known, and neither covers the other version. The row's home is the versions' space, the space is not suspended, and no other space created the key.
- **Complete history.** This device applies everything both contexts cover. Every writer named in the meet and both versions' writers belong to the space. No writer is cut below its sequence in the meet. So a removal learned late, or a rollback that dropped kept versions and left the frontier, ends in no base rather than in an older one. A device that does not know the removal still applies those operations and derives the base they decide.
- **Nothing lost.** For every writer, the base's context covers the frontier and the floor as far as the meet reaches. A lost version the base saw cannot be a better base, and one past the meet is no candidate. A frontier that went with its row is in the floor.
- **One newest candidate.** A candidate is a kept version the meet covers. So a version that a rollback restored, still kept and current, counts only where both versions saw it. One candidate saw all others, and its value matches the hash of its version.
- **Pinned operations.** A context names another writer's operation by sequence, not by hash. So a writer that signs two operations with one sequence could give two devices different histories for the same two versions. The two versions' own chains are pinned by their previous hashes. So the base is by one of these two writers, which also fixes its context. Its context covers every other writer as far as the meet reaches: whatever such a writer signed there is older than the base.

With the first four conditions, the candidates a device kept decide the same maximal write as a device that kept them all, or none. With the last, all such devices hold the same operations wherever the choice depends on them. The cost: edits by a third writer that the base did not see, even to other rows, leave the conflict open.

## Worked examples

Phone P and desktop A share a vault. A is the hub. Clocks are written as small integers.

### Concurrent title edit

1. Note N has title "Plan", version `(A, seq 4, clock 10)`.
2. Offline, P sets the title to "Plan draft" at clock 12. Its context covers A's seq 4, so P's version replaces it locally.
3. A sets the title to "Plan final" at clock 15, also covering only its own seq 4.
4. After exchange, both replicas hold two title versions; neither context covers the other. The winner is greatest `(clock, writer)`: "Plan final" at clock 15. Title is surfaced, so both devices show N with a conflict listing both versions.
5. P keeps "Plan draft". The resolution writes "Plan draft" with a context covering both versions. It replaces both everywhere, and the conflict disappears on every device.

If P had changed the color instead, the two writes touch different groups. Both apply and no conflict exists.

### Delete against edit

1. A permanently deletes note N. The tombstone's context covers every version A had seen.
2. Offline, P edits N's body. P had not seen the deletion, so the tombstone does not cover P's body version.
3. On A, the body version arrives after the deletion and is retained on the tombstoned row. On P, the tombstone arrives after the edit, deletes N, and keeps the edit as retained state. Both replicas compute the same result: N is gone and is a recovery entry.
4. Either device restores it. A new note is created from the winning retained values, and a covering tombstone closes the entry on both devices.

Had P's edit been sealed and applied on A before the deletion, the tombstone would cover it and no recovery entry would exist.

### Duplicate tag name

1. Offline, A creates tag "Work" with id `t2`, and P creates tag "work" with id `t7`. Names compare case-insensitively.
2. After exchange, both tags are live in engine state. Only `t2`, the lower id, is materialized. Notes P tagged with `t7` resolve to `t2`, so every note keeps a "Work" tag.
3. A replica that can seal writes a tombstone for `t7` redirecting to `t2`. If both replicas write one concurrently, the redirects agree. The final state is one tag, `t2`, on both devices.

If P later renames `t7` concurrently with the repair, the rename is discarded with the merged tag; tag names are not recoverable.

### Concurrent reorder

1. Notes X, Y, and Z have keys `a0`, `a1`, `a2`.
2. Offline, A moves Z first: Z gets a key before `a0` at clock 20. P moves Z between X and Y: Z gets a key between `a0` and `a1` at clock 21.
3. Z's order group now has two concurrent versions. The winner is greatest `(clock, writer)`, P's key, so every replica shows X, Z, Y. Order is silent, so no conflict appears.
4. If A had moved X and P had moved Y into the same slot, both would get keys from the same neighbors and could be equal. They sort by id, identically on every replica, and nothing else moves.

### Project subtask depth and dependency cycles

1. Tasks T, U, and V are top-level. Offline, A makes T a subtask of U, and P makes U a subtask of V. Each write is valid alone because tasks nest one level deep.
2. After exchange, T sits under U and U under V, which is two levels. The tree repair detaches the deepest task, T, to the root, and a replica that can seal writes its parent as null. Every replica shows U under V and T at the root.
3. Separately, A adds the dependency "T blocks U" and P adds "U blocks T". Each is a derived-key row with its own key, so neither overwrites the other. Taken in ascending `(clock, writer)`, the later edge closes the cycle and is hidden. Projects shows it as removed to break a cycle. Nothing is sealed, so removing the other edge brings it back.

### Deleted status against move

1. A deletes status S while P, offline, moves task K into S.
2. Referenced settings rows are never tombstoned except with their project: A's delete sets `deleted_at`. The two writes touch different groups and both apply.
3. K stays in S. S is hidden from pickers and settings but still shown where K uses it, so no task points at a missing row.

### Revocation against widening

1. A removes agent T from channel C while P, offline, widens T's membership in C to full history.
2. Both writes touch the membership's access group. The merge ranks a removal above any widening, whatever the clocks say.
3. T ends removed on both devices. When the rows apply on T's executing device, it revokes T's active authorizations in C and stops their runs. Re-adding T is an edit made after seeing the removal, so it wins.

### Fork re-seal

1. Desktop A's disk is cloned to a second machine C, including the writer key and record. Both continue with writer W after its seq 30.
2. C pushes W's seq 31. The hub already stores a different seq 31 from A, refuses with `fork`, and stores both signed operations as fork evidence. A clone whose chain has the same length as the hub's is found through the probe in the hello request instead.
3. The evidence travels to every member. Every replica but the device's own installations excludes both branches of W past seq 30 and restores what they displaced; the anchor seals again the current value of every live group the branch it stored wrote.
4. A and C each create a successor writer, remove W's operations past seq 30 from their own merge state, and re-seal them under the successor with their original clocks, manifest versions, and causal contexts.
5. Every replica receives both successors. Every change from both machines survives and converges like any concurrent edits; a copy destroyed before it re-seals loses its branch.

The re-seal is refused when an operation from another writer already depends on one of the operations being replaced, because renaming them would change what that writer saw.

### Removal against offline edits

1. Phone P, offline, edits note N's title (seq 41) and then its body (seq 42). The anchor A has stored P's writer through seq 40, and desktop D has received seq 41 from P on the LAN.
2. An admin removes P. A sequences the removal with cutoff 40, its stored sequence for P's writer.
3. D applies the removal: seq 41 is excluded, its title version is removed, and the title it superseded comes back. Seq 42 later reaches D through a peer that had not yet applied the removal and is held as excluded without applying. Both leave one late change for N with the title and body values.
4. The admin restores the late change. The restore seals the late title and body under the admin's own writer, which every replica applies as ordinary writes, and the `resolve late` entry closes the late change everywhere. Had the admin discarded it, N would keep the values from before seq 41.

### Late-created row

1. Removed phone P had created quick note Q past its cutoff. Members that held the creation now hide Q, and members that never stored it do not know Q at all.
2. Q appears as a late change of kind created. Restoring seals a create of every group under the admin's writer, so Q reappears on every replica. An honest edit another device made to Q after seeing it keeps its effects once Q is restored.

### Two admins removing each other

1. Admin desktops A and B both take the anchor from the same head, and each handover's epoch removes the other.
2. Every replica that holds both chains sees two candidates out of one instance and freezes the log at that head, whichever chain it received first. Neither removal applies; both desktops are held, so their later operations are stored but not applied.
3. B yields, naming A's handover. The instance now has one candidate every other contestant yielded to, so A's branch is selected on every replica and B's removal applies with its cutoff. Without a yield, the printed recovery kit decides.
