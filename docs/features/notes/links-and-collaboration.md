# Notes links and collaboration

Status: implemented for local links, backlinks, comments, suggestions, mentions, and notifications. Comments and suggestions replicate with the Notes structure between a person's devices and to the members of a shared page. Sharing folders with other people is planned.

Links and mentions store stable identities, not titles. Every surface enforces the same effective access as a direct page read.

## Inline links

Linked text uses semantic anchors. A link shows a preview with its destination, Copy, and Edit, and a click opens it. The link panel edits the destination (a page or a URL) and the link title. Its note search reads titles only, never database rows. Remove link keeps the text. Errors stay visible in the panel.

Pasting a single valid URL onto selected text links the existing words as one undo step. Code blocks and database blocks do not change.

Local links persist as `#notes?page=UUID` with an optional `block=UUID`, and an optional `view=UUID` for a database view. Links copied from the current app origin normalize to this form. Rust validates the identities before saving, and navigation checks that the target is still available. This form is not an operating-system URL scheme or a public sharing URL.

Page and database mentions render as compact inline references. A mention card shows the current title and its route. Metadata loads only on hover intent or activation, and a database card fetches no rows.

Rich paste within the vault keeps mention identities. Missing or invalid metadata degrades to readable text or an ordinary hyperlink.

External links open through a Notes-owned native command, for every URL in Notes and in working-folder Markdown previews. The command allows only HTTP, HTTPS, and email destinations and rejects embedded credentials. It fetches nothing and does not widen the generic opener allowlist.

## Stable links and aliases

Local Notes links resolve to stable page identities. Aliases give pages and database rows alternate names without changing the canonical title.

Title and alias resolution can help migrate imported or typed links. Once a target is chosen, the source stores its stable identity. Ambiguous matches stay unresolved; Notes never picks whichever title appears first.

A name resolves only within the space of the page that holds the link. So a link in a shared page never reaches a reader's personal page, and every member resolves it the same way.

## Backlinks

Backlinks derive from child pages, mentions, local links, comments, database relations, and alias-aware resolution. They are a rebuildable projection, not canonical relationship data.

A page never reveals the title, count, comment, row, or project context of a source that the reader cannot access.

## Unresolved links

Unresolved local links stay visible and indexed with their source context. Resolving one rewrites the source to a stable page ID. Resolution checks that the source still holds the link and that the target is accessible, so a stale result never rewrites newer content.

## Link facts and graph views

Link facts derive a graph across pages, row pages, blocks, properties, comments, managed files, application objects, and external URLs. Graph and related-content views are projections that can be rebuilt from canonical data.

## Comments

Notes supports page discussions, block comment threads, and inline text-range anchors. Comments carry an author, status, attachments, emoji reactions, and mentions.

Read state, muted discussions, and per-page notification levels are local preferences, not content. The levels are mentions and reminders, mentions only, or off.

- Page discussions appear under the title, or under the properties on row pages.
- A header button summarizes the latest discussion, gives the page's notification settings, and opens the All discussions panel.
- Resolving a thread never deletes it.
- Inline anchors keep surrounding context, so Notes can find a moved or edited range or report it stale.
- Duplicating a block copies only the comments of the person duplicating, and a copied thread that someone else resolved reopens, because a copy may not claim another person's authorship.

## Suggestions

Suggestions store original and proposed text, anchors, author, version, and accepted or rejected state. Applying a suggestion checks the current block and base context. A conflict stays visible for review; Notes never edits the wrong text.

## Mentions and notifications

Rich text can mention people, pages, databases, dates, projects, Project tasks, and Calendar events. Live state, such as the Focus timer or the Music queue, is not mentionable.

Task and event suggestions come only from the projects in the page's project group, so collaborators see the same scope. Pages outside a project and comments offer no task or event suggestions.

Date mentions accept relative days, weekdays, numeric dates, month names in the active language or English, and a trailing time (`3pm`). A date without a year falls in the current year. A leading reminder word (`remind`, `recordar`) turns the mention into a reminder. Times are floating wall times, and reminders read them in the device's current zone.

Reminder and participant mentions, and database dates with a reminder, create local notifications. The local application or platform scheduler delivers them, never a hosted service.

Mentions of pages, databases, people, projects, tasks, and events store only the target id and kind, never a title or name. Each device resolves the label from its own data. A target the device cannot resolve shows "No access", or "Unknown person" for a person, with no title. So a title never reaches a reader who cannot open the page. Exports and backlink snippets currently omit the label of an id-only mention.

The mention catalog loads only while a mention menu is open, and opening a note never reads database rows for mentions.

- Every mention is one atomic token in the editor.
- A project mention opens the project, a task mention opens the task detail, and an event mention opens Calendar. A person mention is not navigable.
- A mention card shows context, such as a task's project or an event's date, time, and location.

Clicking a date mention opens the date editor shared with database date properties. It edits the day, time, end date, spelling, and reminder. Date-only mentions offer reminders whole days before, so the reminder keeps its usual hour. An edit rewrites the chip text, so a relative chip such as "Tomorrow" becomes a fixed date.

The mention menu groups suggestions by kind. Its people group offers an invite panel, which stays an [unavailable control](../collaboration/README.md#unavailable-controls).

Notification previews and deep links obey the same effective page access as direct reads.

## Collaboration operations

Comment and suggestion changes use explicit state transitions. Resolve, reopen, accept, and reject check the version they were based on.

Comment threads, comments, reactions, and suggestions replicate by the merge rules in [Notes and Projects](../../data/schema/notes-and-projects.md#sync). Read and mute state stays on each device.

Conflict cards and history versions name each author from the viewer's own identity, contacts, and the space's members, or show an unknown person. No replicated row stores a name.

In a shared space, every command checks each row that it changes, including every row a trash, restore, or delete cascades into. A page alias must be unique in the space. A Notion API import into a shared space names the importing person as the author of imported comments.

**Limits:** a commenter cannot withdraw their own suggestion, because deciding a suggestion requires Can edit. Only a thread's creator or an editor places or moves its inline anchor.

## Access

Implemented in source, with physical two-person acceptance pending.

A page's Share action opens the Share dialog from [Contacts and invitations](../collaboration/README.md#share-dialog). The levels are Can view, Can comment, Can edit, and Full access. The page, its blocks, subpages, databases, comments, and suggestions replicate to the members.

A folder cannot be shared, because a folder belongs to its project and no shared space carries projects. Its Share dialog says so.

**Planned:** group-wide, project-wide, folder-subtree, comment, or task-context access. Project membership alone does not give access to every note.

A page never moves between spaces, for example from a personal folder into a shared one. Every way to move a page there offers a copy instead:

1. A confirmation names who gains and who loses access, and says that comments and history do not move.
2. The copy duplicates the page and its subpages. It keeps only the person's own comments and starts without history.
3. The original moves to the trash only after the copy lands.

The copy is refused, with the reason, when the person's access does not allow it, or when a subpage inside is shared on its own. Other blocks never move into another space.

Links in a shared page that point outside its space show as "No access" to members who cannot read the target.

Search, backlinks, mentions, notifications, history, templates, imports, exports, Chat links, reports, and AI context packages enforce the same effective access as direct page reads.

Inviting a participant requires an explicit history-visibility choice when prior content would become readable. Revocation stops future reads, exports, notifications, key access, and context assembly. It does not rewrite legitimate shared history.

## Sync direction

Local editing stays SQLite-canonical. One person's devices replicate pages, blocks, databases, comments, suggestions, and assets as signed operations, as [Sync](../../data/sync.md) describes. A shared page replicates to its members the same way, sealed for the page's space.

When two people or devices edit the same paragraph at once, a conflict card above the page shows each version with its author and time ([Editor](editor.md#persistence)). The user keeps either version or both. Every version that a choice sets aside stays restorable from page history. **Deferred:** character-level merging of concurrent typing.

The [sync](../../data/sync.md) and [access-control](../../data/access-control.md) specifications own encryption, key distribution, offline revocation, and multi-author conflicts.

## Daily and project notes

Project-note membership is implemented as page metadata and project-scoped navigation. Daily notes are planned. Both are conventions over normal Notes pages, not separate Markdown folders or parallel document models.
