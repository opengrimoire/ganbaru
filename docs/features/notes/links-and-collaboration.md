# Notes links and collaboration

Status: implemented for local links, backlinks, comments, suggestions, mentions, and notifications. Comments and suggestions replicate with the Notes structure between linked devices and to the members of a shared page; sharing folders with other people is planned.

## Inline links

Linked text uses semantic anchors. Hovering a link in the editor opens a small floating preview with its destination, Copy, and Edit; clicking the link opens it. Ctrl/Cmd+K or Edit opens an anchored panel with Page or URL and Link title fields, where note titles can be searched without reading database rows. Applying keeps surrounding text and formatting, and Remove link keeps the text. Link panels float outside the document layout, and invalid destinations, stale selections, and failed actions stay visible in the panel.

Pasting a single valid URL onto selected text links the existing words, including across a document selection as one undo step; code blocks and database blocks are unchanged.

Local links persist as `#notes?page=UUID` with an optional `block=UUID`; a link to a database view adds `view=UUID` beside its block and opens that database with the view selected. Links copied from the current app origin normalize to this form. Rust validates the identities before saving, and navigation checks whether the target is still available. This is not an operating-system URL scheme or a public sharing URL.

Page and database mentions render as compact inline references. Hovering shows the current title with its route above it, from project group and project through folders and parent notes; a database's route ends with the note that holds it, and its card adds a schematic preview that fetches no rows. Metadata loads only on hover intent or activation. Clicking a database mention opens its database surface. Within the vault, rich clipboard paste keeps mention identities without duplicating their destinations; missing or invalid metadata degrades to readable text or an ordinary hyperlink.

External links, including bookmark, embed, link preview, and media block URLs and links in working-folder Markdown previews, open through a Notes-owned native command that allows only HTTP, HTTPS, and email destinations, rejects embedded credentials, fetches nothing, and does not widen the generic opener allowlist. Local references stay within Notes navigation.

## Stable links and aliases

Local Notes links resolve to stable page identities when known. Aliases provide alternate names for pages and database rows without changing the canonical title.

Title and alias resolution can help migrate imported or typed links, but once a target is chosen the source should store stable identity. Ambiguous matches remain unresolved rather than selecting whichever title appears first. A name resolves only within the space of the page holding the link, so a link in a shared page never reaches a reader's personal page and every member resolves it alike; resolving an unresolved link accepts only a page of that space.

## Backlinks

Backlinks derive from child-page blocks, page mentions, local Notes links, comments, database relations, supported local-object mentions, and alias-aware resolution. They are a rebuildable projection, not canonical relationship data.

Backlinks respect access. A page never reveals the title, count, comment, row, or project context of an inaccessible source.

## Unresolved links

Unresolved local links remain visible and indexed with their source context. Resolving one rewrites the source to a stable page ID through the normal canonical command.

Resolution validates the source still contains the expected link and the selected target is active and accessible. A stale result does not rewrite newer content.

## Link facts and graph views

Link facts derive a graph across pages, row pages, blocks, properties, comments, managed files, application objects, and external URLs. Graph and related-content views are projections and can be rebuilt from canonical data.

## Comments

Notes supports page discussions, block comment threads, and inline text-range anchors. Comments retain author snapshots, status, timestamps, attachments, emoji reactions, and soft-delete state. Comment text can mention dates, people, and pages, and can attach files. Per-user read state, muted discussions, and per-page notification levels (mentions and reminders, mentions only, or off) are local preferences rather than content.

Page discussions appear under the title and, on row pages, under the properties. Once a page has discussions, a header button summarizes the latest comment of the most recently active open discussion with the page's notification settings and a way into the All discussions panel, which filters open, resolved, or all discussions. Resolving a thread does not delete it. Inline anchors retain surrounding context so a moved or edited range can be identified or reported stale. Duplicating a block copies only the comments the person duplicating wrote, reopening a copied thread that someone else resolved, since a copy may not claim another person's authorship.

## Suggestions

Suggestions store original and proposed text, range and context anchors, author, version, and accepted or rejected state. Applying a suggestion checks the current block and base context. Conflicts remain visible for review rather than editing the wrong text.

## Mentions and notifications

Rich text can mention people, pages, databases, dates, projects, Project tasks, and Calendar events. Live state such as the Focus timer or the Music queue is not mentionable. Task and Calendar event suggestions come only from the projects in the page's project group (its own project and the active projects beside it), so collaborators see the same scope; pages outside a project and comments offer none, while projects stay mentionable everywhere. Date mentions understand relative days, weekdays, numeric dates (`2025-12-2`), and month names in the active language or English (`oct 30`, `30 de octubre`); a date typed without a year falls in the current year. A trailing time needs a colon or am/pm (`12:1` is 12:01, `3pm`), applies to every suggested day, and is stored as a floating wall time that reminders read in the device's current zone. A leading reminder word (`remind`, `recordar`) turns the mention into a reminder. Reminder and participant mentions, and database date values with a reminder, can create local notification rows. Delivery is owned by the local application or platform scheduler and never by a hosted Notes service.

Mentions of pages, databases, people, projects, tasks, and Calendar events store the target id and kind only, never a title or name. Each device resolves the label from its own data when it renders, and a target it cannot resolve shows "No access" (or "Unknown person" for a person) with no title, so a title never travels to a reader who cannot open the page. Date mentions keep their text. Exports and backlink snippets currently omit the label of an id-only mention.

The mention catalog loads only while a mention menu is open, so opening a note never reads database rows for mentions.

Every mention is one atomic token in the editor: the caret cannot enter it, one arrow key or Shift+arrow press crosses it, one Backspace or Delete removes it whole, and formatting or partial selections widen to cover it. Its icon is decoration that follows the selection highlight but is never copied as text, while rich copy and paste keep the identity of every mention kind. Project mentions show the project's icon, project and task mentions open Projects (a task opens in its project with its detail open), Calendar event mentions open Calendar, and people mentions are not navigable. Clicking a date mention in the editor opens the date editor shared with database date properties: day, time, end date, spelling (full, short, numeric, or year-month-day), reminder with how early it fires, and removal. Timed mentions offer minutes, hours, days, or a week before; date-only mentions offer whole days or a week before, so the reminder keeps its usual hour, and a minute offset falls back to the date itself when the time is removed. An edit rewrites the chip text in the chosen spelling, so relative chips such as "Tomorrow" become fixed dates once edited; times stay floating wall times. Hovering any mention with a mouse or pen opens the same kind of card: a project shows its group, when it has one, above its name, a task its group and project, and a Calendar event its calendar, with its date and time and location read from Calendar storage regardless of the range Calendar has loaded. A date shows the spelled date and its reminder, with how early it fires; a person shows their name only.

The editor mention menu groups suggestions by kind (dates, people, pages, projects, Calendar), shows each page or database with its route, and collapses long groups behind a "more results" row. People always offer an invite panel with the final layout; sending invitations stays unavailable until shared access exists.

Notification previews and deep links obey the same effective page access as direct reads.

## Collaboration operations

Comment and suggestion mutations write their rows directly with explicit state transitions, and resolve, reopen, accept, and reject validate the version they were based on. Across devices, comment threads, comments, reactions, and suggestions replicate as described in [Notes and Projects](../../data/schema/notes-and-projects.md#sync): concurrent edits, resolves, and deletes of one comment all apply, an accepted suggestion outranks a concurrent reject, and two devices editing one comment body or one discussion's status surface a conflict on the page. Conflict cards and history versions name the person behind each version from the viewer's own identity, contacts, and the space's members, and show an unknown person otherwise; no name is stored in a replicated row. Read and mute state stays on each device.

In a shared space, every command checks each row it changes: a trash, restore, or permanent delete checks every nested page, block, and database row it cascades into, and adding a page alias refuses a name another page of the space holds, checked inside the write. A Notion API import into a shared space names the importing person as the author of imported comments. **Limits:** a commenter cannot withdraw their own suggestion, since deciding a suggestion needs Can edit in the sync write rules. Only a thread's creator or an editor places or moves its inline anchor.

## Access

Implemented in source, with physical two-person acceptance pending: a page's Share action in its header or row menu and a database view's for its containing page open the Share dialog from [Contacts and invitations](../collaboration/README.md#share-dialog) with the levels Can view, Can comment, Can edit, and Full access, and the page, its blocks, subpages, databases, comments, and suggestions replicate to the members. A folder's Share action in its row menu opens the same dialog, which says the folder can't be shared, because a folder belongs to its project and no shared space carries projects ([Collaboration security](../../data/security/collaboration.md)). **Planned:** group-wide, project-wide, folder-subtree, comment, or task-context access. Project membership alone does not imply access to every Note.

Implemented in source, with physical two-person acceptance pending: a page never moves between spaces, such as from a personal folder into a shared one. Every way of moving a page there (drag, Move to, a subpage block moved to another page) offers a copy instead, after a confirmation that names who gains and who loses access and says comments and history do not move; the copy is a duplicate of the page and its subpages in the destination, keeping only the person's own comments and starting without history, and the original moves to the trash only once the copy lands, after which the copy is selected. The copy is refused, with the reason, when the person's access does not allow adding to the destination or removing the original, or when a subpage inside is shared on its own, naming those subpages. Only one copy runs at a time, with its progress shown, and a refusal a retry cannot change offers no retry. Other blocks never move into another space, and every refused change shows a localized reason. Links in a shared page that point outside its space show as "No access" to members who cannot read the target.

Search, backlinks, mentions, notifications, history, templates, imports, exports, Chat links, reports, and AI context packages enforce the same effective access as direct page reads.

Inviting a participant requires an explicit history-visibility choice when prior content would become readable. Revocation stops future reads, exports, notifications, key access, and context assembly without rewriting legitimate shared history.

## Sync direction

Local editing remains SQLite-canonical. One person's linked devices replicate the page and block graph, databases, comments, suggestions, and assets as signed operations, as described in [Device linking and synchronization](../../data/sync.md), and a shared page replicates to its members the same way, sealed for the page's space. Two people or devices editing the same paragraph at once produce a conflict card above the page that shows both versions with their formatting, who wrote each, and when, and offers keeping either one or both as separate blocks. Undo on the card reverses a choice until the card is hidden or the window closes, and every version a choice sets aside stays restorable from page history after that. Character-level merging of concurrent typing is not available (**Deferred**).

Exact encryption, key distribution, offline revocation, and multi-author conflict behavior belong to the [sync](../../data/sync.md) and [access-control](../../data/access-control.md) specifications.

## Daily and project notes

Project-note membership is implemented as page metadata and project-scoped navigation. Daily notes remain planned. Both are conventions over normal Notes pages, not separate Markdown folders or parallel document models.
