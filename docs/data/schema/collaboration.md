# Collaboration

Source: `crates/ganbaru-db/migrations/`, `crates/ganbaru-collaboration/`, and `apps/client/src-tauri/app/src/collaboration/`.

Collaboration tables split into three groups by where they travel. [Contacts and invitations](../../features/collaboration/README.md) owns the behavior and [Sync](../sync.md) owns delivery and authority.

- **Personal and replicated between the person's devices:** `collaboration_records` (sync table 449) holds the invitations and codes the person issued, the invitations they received, and their joins. Each row is a written-once record plus a state whose leading rank only grows, so devices merge by rank.
- **Replicated inside the shared space they name:** `collaboration_space_members` (table 450) is the name, full name, color, and signed contact card each member publishes, written only by that member, so people who are not contacts still show a name and can send each other contact requests. `collaboration_scope_context` (table 451) is the ancestor context a space's managers choose to show, nearest first, written only by a person who may manage the space.
- **Device-local, never sealed or sent:** `collaboration_mailbox` (the relay mailbox this device created and polls), `collaboration_mailbox_deferred` (authentic mailbox messages newer than this build, kept sealed until an update reads them), `contact_mailbox_answers` (answers owed to contact requests that arrived by mailbox), `collaboration_regrants` and `collaboration_acceptances` (resend schedules of joins in flight), `collaboration_code_offers` (what an approved code redemption grants, and when the code stops working), `collaboration_transfer_offers` and `collaboration_declined_transfer_offers` (ownership offers and the newest declined one per space), `collaboration_private_admissions` (the people the founding device still means to admit to a private channel or direct conversation it created), and `collaboration_shells` (places in the tree for shared roots whose project or folder this person cannot see, derived from the space context).

`collaboration_placements` is each person's own arrangement of a project or shared root in their sidebar. Its key is the root's id with no reference to the root, so a root of any kind fits.

A device-local row is deleted once its exchange ends (issued, declined, lapsed, or superseded by the space log), and the declined offer row stays only until every offer made at or before it has expired, so the mailbox cannot bring a declined offer back.
