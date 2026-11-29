# Collaboration space decisions

**Status: Partial.** Recorded 2026-11-23. The engine implements spaces, home resolution, the seal firewall, containment, and binds, and the app founds shared spaces for the kinds a release shares, with people, access levels, and ownership transfer implemented in source ([Contacts and invitations](../../features/collaboration/README.md)). The rules themselves are specified in [Spaces and binds](../../algorithms/sync/spaces.md), and authority inside one space in [Sync topology and authority](sync-topology-and-authority.md).

## Constraints

- Sharing a project, a Notes folder or page, or a Chat channel must not expose anything else in the vault to the people it is shared with.
- A member of a shared space may be hostile. What they sign must not change, delete, or reveal rows outside that space.
- Sharing content that already exists must keep its ids and links.
- Domain code, queries, and transactions should not have to know which space a row lives in.

## Decisions

### A space is the unit of confidentiality

A narrower or wider audience is always another space, never a filter inside one. Encryption cannot hide part of a space from someone who holds its key, and a writer's hash chain cannot be handed out in part. "Who can open this item" therefore maps to one space per shared item, with its own people.

### One database, one home per row

All spaces live in the one vault database, and each replicated row has exactly one home space. Domain queries, foreign keys, search, and transactions stay as they are. A database per space was rejected: every domain would need a fan-out layer, cross-database writes would not be atomic, and each shared page would carry a full schema.

### Routing is declared, not coded

Every replicated table has a scope rule and a write rule in one manifest file, and conformance fails for a table without one. The file is the whole confidentiality and write-authority map and can be reviewed as one unit. A new table cannot leak by omission, because an undeclared table fails the build.

### A small set of scope roots

A shared space can be rooted at a project, a Notes folder, a Notes page, a Chat channel, or a direct conversation inside a shared project. Calendar, Focus, Music, Quick notes, preferences, themes, contacts, and distraction data stay personal, including a person's time blocks and task to event links for shared tasks. This covers projects, notes, and channels with the smallest set; a person's schedule for a shared task is their own planning.

### Sharing existing content is a bind with cutoffs

Sharing in place is one authorization entry that re-homes the rows under a root, with a cutoff per writer. Nothing is tombstoned or given a new id, so links stay valid and the bind itself is one small entry. It reuses the cutoff machinery of device removal. Tombstones with redirects to copied rows were rejected for the rewrite they need and the ids they change.

The moved rows' versions stay in the parent's log, which another person's device never reads, so the parent's anchor restates each live moved row once in the new space's log as a baseline Create signed by its own writer there. Receivers judge it as any Create of that writer, so a baseline cannot claim authorship its writer could not have; a row whose write rules deny that writer stays out, and the space builds no checkpoint while one does. A cheaper unsigned snapshot of the base was rejected because receivers could not verify who wrote it.

### The state at the cutoffs is the base of the new space

Contexts are version vectors over the writers of one space, so versions from the old space need an explicit rule to lose against new ones: every version written in the new space supersedes them. A change past a cutoff to a re-homed row is applied by no one; its author's device captures it again into the new space when it is a member. An operation sealed after its writer had settled the bind that still touches a re-homed row from the old space is invalid. The operation header's authorization revision already tells whether the author knew about the bind, which separates an honest race from a violation.

### A new scope is pending until its bind

A scope starts as pending on the device that proposed it, and captures under it are held instead of sealing into the parent space. A private channel created offline must not become readable by the whole project while the anchor is away. When the anchor refuses, the content stays held and the interface offers a retry or sharing with everyone in the parent (planned).

### Moving between spaces is copy then delete

Dragging content between spaces copies it with fresh ids and deletes the original, behind a warning that names who gains or loses access (planned). In-place moves across spaces are deferred. This keeps the rule "an operation of a space touches only rows of that space" absolute, which is the main defense against a hostile member, and moves are rare next to sharing in place.

### Stop sharing keeps the space

Stopping a share removes the other people and rotates the key (planned). The space stays with one member and is never merged back, so there is no reverse migration and sharing again later is one admission.

### Unique values are per space

Unique classes such as page aliases and names are evaluated per space, and SQL unique indexes that would span spaces become plain indexes with a deterministic preference on lookup (planned). A member cannot see, and must not learn about, names in a person's other spaces.
