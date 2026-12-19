# Notes links and collaboration

Status: implemented for local links, backlinks, comments, suggestions, mentions, and notifications. Comments and suggestions replicate with the Notes structure between a person's devices and to the members of a shared page. Sharing folders with other people is planned.

Links and mentions store stable identities, not titles. Every surface enforces the same effective access as a direct page read.

## Inline links

Linked text uses semantic anchors. A link shows a preview with its destination, Copy, and Edit, and a click opens it. The link panel edits Page or URL and Link title. Its note search reads titles only, never database rows. Applying a link keeps surrounding text and formatting, and Remove link keeps the text. Invalid destinations, stale selections, and failed actions stay visible in the panel.

Pasting a single valid URL onto selected text links the existing words as one undo step, even across a document selection. Code blocks and database blocks do not change.

Local links persist as `#notes?page=UUID` with an optional `block=UUID`. A link to a database view adds `view=UUID` beside its block and opens that database with the view selected. Links copied from the current app origin normalize to this form. Rust validates the identities before saving, and navigation checks that the target is still available. This form is not an operating-system URL scheme or a public sharing URL.

Page and database mentions render as compact inline references. A mention card shows the current title and its route: project group, project, folders, and parent notes. A database route ends with the note that holds it, and its card shows a schematic preview that fetches no rows. Metadata loads only on hover intent or activation. Clicking a database mention opens its database surface.

Rich clipboard paste within the vault keeps mention identities without duplicating their destinations. Missing or invalid metadata degrades to readable text or an ordinary hyperlink.

External links open through a Notes-owned native command. This covers bookmark, embed, link preview, and media block URLs, and links in working-folder Markdown previews. The command allows only HTTP, HTTPS, and email destinations and rejects embedded credentials. It fetches nothing and does not widen the generic opener allowlist. Local references stay within Notes navigation.

## Stable links and aliases

Local Notes links resolve to stable page identities when known. Aliases give pages and database rows alternate names without changing the canonical title.

Title and alias resolution can help migrate imported or typed links. Once a target is chosen, the source stores its stable identity. Ambiguous matches stay unresolved; Notes never picks whichever title appears first.

A name resolves only within the space of the page that holds the link. A link in a shared page therefore never reaches a reader's personal page, and every member resolves it the same way. Resolving an unresolved link accepts only a page of that space.

## Backlinks

Backlinks derive from child-page blocks, page mentions, local Notes links, comments, database relations, supported local-object mentions, and alias-aware resolution. They are a rebuildable projection, not canonical relationship data.

Backlinks respect access. A page never reveals the title, count, comment, row, or project context of a source that the reader cannot access.

## Unresolved links

Unresolved local links stay visible and indexed with their source context. Resolving one rewrites the source to a stable page ID through the normal canonical command.

Resolution checks that the source still contains the expected link and that the selected target is active and accessible. A stale result never rewrites newer content.

## Link facts and graph views

Link facts derive a graph across pages, row pages, blocks, properties, comments, managed files, application objects, and external URLs. Graph and related-content views are projections that can be rebuilt from canonical data.

## Comments

Notes supports page discussions, block comment threads, and inline text-range anchors. Comments keep author snapshots, status, timestamps, attachments, emoji reactions, and soft-delete state. Comment text can mention dates, people, and pages, and can attach files.

Per-user read state, muted discussions, and per-page notification levels are local preferences, not content. The levels are mentions and reminders, mentions only, or off.

- Page discussions appear under the title. On row pages they appear under the properties.
- When a page has discussions, a header button summarizes the latest comment of the most recently active open discussion. It also gives the page's notification settings and opens the All discussions panel, which filters open, resolved, or all discussions.
- Resolving a thread never deletes it.
- Inline anchors keep surrounding context, so Notes can find a moved or edited range or report it stale.
- Duplicating a block copies only the comments that the person duplicating wrote. A copied thread that someone else resolved reopens, because a copy may not claim another person's authorship.

## Suggestions

Suggestions store original and proposed text, range and context anchors, author, version, and accepted or rejected state. Applying a suggestion checks the current block and base context. A conflict stays visible for review; Notes never edits the wrong text.

## Mentions and notifications

Rich text can mention people, pages, databases, dates, projects, Project tasks, and Calendar events. Live state, such as the Focus timer or the Music queue, is not mentionable.

Task and Calendar event suggestions come only from the projects in the page's project group: its own project and the active projects beside it. So collaborators see the same scope. Pages outside a project and comments offer no task or event suggestions. Projects stay mentionable everywhere.

Date mentions accept these inputs:

- Relative days, weekdays, and numeric dates (`2025-12-2`).
- Month names in the active language or English (`oct 30`, `30 de octubre`). A date without a year falls in the current year.
- A trailing time with a colon or am/pm (`12:1` is 12:01, `3pm`). The time applies to every suggested day.
- A leading reminder word (`remind`, `recordar`), which turns the mention into a reminder.

Times are stored as floating wall times, and reminders read them in the device's current zone.

Reminder and participant mentions, and database date values with a reminder, can create local notification rows. The local application or platform scheduler owns delivery, never a hosted Notes service.

Mentions of pages, databases, people, projects, tasks, and Calendar events store only the target id and kind, never a title or name. Each device resolves the label from its own data when it renders. A target that the device cannot resolve shows "No access", or "Unknown person" for a person, with no title. So a title never reaches a reader who cannot open the page. Date mentions keep their text. Exports and backlink snippets currently omit the label of an id-only mention.

The mention catalog loads only while a mention menu is open. Opening a note never reads database rows for mentions.

- Every mention is one atomic token in the editor. Selection, deletion, and formatting treat it as a whole.
- Its icon is decoration and is never copied as text. Rich copy and paste keep the identity of every mention kind.
- A project mention opens the project. A task mention opens the task in its project with its detail open. A Calendar event mention opens Calendar. A person mention is not navigable.
- A mention card shows context: a project's group, a task's group and project, or an event's calendar, date, time, and location. Event details come from Calendar storage, whatever range Calendar has loaded.
- A date card shows the spelled date and its reminder with how early it fires. A person card shows the name only.

Clicking a date mention opens the date editor shared with database date properties. It edits the day, time, end date, spelling, reminder with how early it fires, and removal. Spellings are full, short, numeric, or year-month-day.

- Timed mentions offer reminders minutes, hours, days, or a week before.
- Date-only mentions offer whole days or a week before, so the reminder keeps its usual hour.
- A minute offset falls back to the date itself when the time is removed.
- An edit rewrites the chip text in the chosen spelling, so a relative chip such as "Tomorrow" becomes a fixed date. Times stay floating wall times.

The mention menu groups suggestions by kind: dates, people, pages, projects, and Calendar. It shows each page or database with its route and collapses long groups behind a "more results" row. People always offer an invite panel with the final layout. Sending invitations from it stays unavailable until shared access exists.

Notification previews and deep links obey the same effective page access as direct reads.

## Collaboration operations

Comment and suggestion mutations write their rows directly with explicit state transitions. Resolve, reopen, accept, and reject validate the version they were based on.

Comment threads, comments, reactions, and suggestions replicate across devices by the merge rules in [Notes and Projects](../../data/schema/notes-and-projects.md#sync). Two devices that edit one comment body or one discussion's status produce a conflict on the page. Read and mute state stays on each device.

Conflict cards and history versions name the person behind each version from the viewer's own identity, contacts, and the space's members. Otherwise they show an unknown person. No replicated row stores a name.

In a shared space, every command checks each row that it changes:

- A trash, restore, or permanent delete checks every nested page, block, and database row it cascades into.
- Adding a page alias refuses a name that another page of the space holds. The check runs inside the write.
- A Notion API import into a shared space names the importing person as the author of imported comments.

**Limits:** a commenter cannot withdraw their own suggestion, because the sync write rules require Can edit to decide a suggestion. Only a thread's creator or an editor places or moves its inline anchor.

## Access

Implemented in source, with physical two-person acceptance pending.

A page's Share action opens the Share dialog from [Contacts and invitations](../collaboration/README.md#share-dialog). The action is in the page header and row menu, and on a database view for its containing page. The levels are Can view, Can comment, Can edit, and Full access. The page, its blocks, subpages, databases, comments, and suggestions replicate to the members.

A folder's Share action opens the same dialog, which says that the folder cannot be shared. A folder belongs to its project, and no shared space carries projects. See [Collaboration security](../../data/security/collaboration.md).

**Planned:** group-wide, project-wide, folder-subtree, comment, or task-context access. Project membership alone does not give access to every note.

A page never moves between spaces, for example from a personal folder into a shared one. Every way to move a page there offers a copy instead: drag, Move into note, or a subpage block moved to another page.

1. A confirmation names who gains and who loses access, and says that comments and history do not move.
2. The copy duplicates the page and its subpages in the destination. It keeps only the person's own comments and starts without history.
3. The original moves to the trash only after the copy lands. Then the copy is selected.

The copy is refused, with the reason, in these cases:

- The person's access does not allow adding to the destination or removing the original.
- A subpage inside is shared on its own. The refusal names those subpages.

Only one copy runs at a time, and it shows its progress. A refusal that a retry cannot change offers no retry. Other blocks never move into another space. Every refused change shows a localized reason.

Links in a shared page that point outside its space show as "No access" to members who cannot read the target.

Search, backlinks, mentions, notifications, history, templates, imports, exports, Chat links, reports, and AI context packages enforce the same effective access as direct page reads.

Inviting a participant requires an explicit history-visibility choice when prior content would become readable. Revocation stops future reads, exports, notifications, key access, and context assembly. It does not rewrite legitimate shared history.

## Sync direction

Local editing stays SQLite-canonical. One person's devices replicate the page and block graph, databases, comments, suggestions, and assets as signed operations, as [Sync](../../data/sync.md) describes. A shared page replicates to its members the same way, sealed for the page's space.

When two people or devices edit the same paragraph at once, a conflict card above the page shows each version with its formatting, author, and time, as [Editor](editor.md#persistence) describes. The user keeps either version or both as separate blocks, and can undo the choice until the card is hidden or the window closes. Every version that a choice sets aside stays restorable from page history. **Deferred:** character-level merging of concurrent typing.

The [sync](../../data/sync.md) and [access-control](../../data/access-control.md) specifications own exact encryption, key distribution, offline revocation, and multi-author conflict behavior.

## Daily and project notes

Project-note membership is implemented as page metadata and project-scoped navigation. Daily notes are planned. Both are conventions over normal Notes pages, not separate Markdown folders or parallel document models.
