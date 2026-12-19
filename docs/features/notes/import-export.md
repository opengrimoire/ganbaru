# Notes import and export

Status: implemented with documented loss diagnostics.

Imports create canonical SQLite pages, blocks, rows, comments, and assets. Exports are derivative views or diagnostic snapshots. A file never becomes authoritative because it exists.

## Shared safety rules

- Every external response, file, archive entry, path, payload, and identifier is untrusted.
- Imports preview or prepare content before canonical writes when the format supports it.
- One canonical transaction owns each accepted unit of imported data.
- Local file references are copied only through the bounded managed-asset policy.
- Unsupported content is preserved visibly or reported. It never disappears silently.
- Diagnostics never include secrets or inaccessible content.
- Exports state their loss boundaries and whether they include asset bytes.

## Markdown import

Markdown import creates a new page with normal blocks. It keeps heading levels 1 through 6. It supports paragraphs, safe inline links, lists, to-dos, quotes, dividers, fenced code, supported images, and simple tables. Safe frontmatter can provide a title.

Unknown frontmatter, unsafe or local file references, unsupported HTML, reference definitions, and syntax that Notes cannot represent return diagnostics. Unsupported source can become a visible preservation block when useful.

Limits, shared with HTML import:

- A page import accepts up to 1,000 blocks. The count runs while parsing, so an oversized table stops early.
- A table wider than the Notes limit of 100 columns becomes an unsupported block with a note. The import does not fail.

Imported Markdown records provenance. The source text is not kept as editable authority.

## HTML import

HTML import sanitizes before conversion. It supports common text formatting, heading levels 1 through 6, links, lists, checkbox items, quotes, preformatted code, dividers, callouts, toggles, simple tables, and explicitly kept supported HTTPS media.

Import removes and reports scripts, styles, event attributes, unsafe URLs, SVG, iframes, and unapproved embedded content. Local and relative media references need the managed import-file flow. A document that nests elements more than 256 levels deep is rejected with an error before sanitizing or conversion. Deep markup thus cannot exhaust the stack or stall the HTML parser.

## Notion API import

Notion API import uses a user-provided integration token for the current request only. The token is never stored in SQLite, configuration, page payloads, comments, or diagnostics.

The adapter targets public Notion API version `2026-03-11`. It imports selected pages, recursively paginated block children, data-source schemas and rows, unresolved comments, and optional users. Users choose pages and data sources by ID or by Notion link. Every object ID, typed or returned by Notion, must be a 32-digit hex UUID and is sent in canonical form. So no input can change the API path or query.

- Responses stream into strict byte limits before JSON parsing and must have a JSON media type.
- Pagination and object counts are bounded, and repeated cursors are detected.
- Retry waits are capped, and the request cancels when the operation is dropped.
- Remote response bodies never appear in errors.

Limits:

- Each page or row body accepts up to 5,000 blocks.
- One import makes at most 50,000 API requests and fetches at most 100,000 blocks.
- After 20,000 comments, later comments are skipped with a note.

The user can stop a running import. Closing the dialog lets the import finish in the background. A stop, or reaching the request or block budget, keeps every source finished before it. It skips the source in progress and later ones, with a note that names where it stopped, and rebuilds search and link indexes.

Supported objects convert to local Notion-shaped contracts.

- A bookmark, embed, or link preview whose URL uses a blocked scheme keeps its caption and loses only the URL, with a note.
- An embed or link preview with another safe link, such as `mailto:`, becomes a bookmark.
- Unsupported blocks become visible placeholders.
- Unsupported properties degrade only through an explicit documented representation and a diagnostic.
- Provider-hosted file URLs and upload identities are not downloaded automatically.

## Notion export-folder import

The user chooses an already downloaded Notion export folder with the native folder picker. The webview cannot name the folder. Canceling the picker is an ordinary outcome.

- The filesystem root, the home folder, any folder that contains the home folder, and folders inside the active vault are rejected. A broad selection cannot import unrelated documents.
- The scan has a bounded depth, a total budget of visited files and folders, and a cap on importable files. Reaching a budget stops the import with an error.
- The scan excludes hidden files, unsafe paths, symbolic links and Windows junctions, special files, and workspace sitemap artifacts. Each skipped link is reported.
- Files are read only when they resolve inside the chosen folder.
- Import notes are capped, and the rest are summarized.

Markdown and HTML files reuse the canonical importers. Local links between exported files become local Notes targets where identity can be established. Local assets are copied only when the user turns on copying, which is off by default, and the shared boundary validates the source.

CSV files can rebuild data sources. The first column becomes the title, the other columns become compatible properties, and non-empty rows become row pages. A matching Markdown or HTML file can supply a row page body instead of creating a duplicate page.

Limits:

- Each exported page or row body accepts up to 5,000 blocks, as in Notion API import.
- One folder import accepts up to 500,000 blocks in total.
- A file that cannot be read or parsed, such as one over the size or nesting limits, or that would pass the folder total, is skipped with a note. The rest of the folder imports.
- Each referenced local file is copied once per import. Copying stops with a note after about 1 GiB of files.

## CSV database import

CSV import into an existing data source runs a dry run first. Column mapping can use the property name or its stable identity. The preview reports mapped and skipped columns, valid and invalid rows, and row-level diagnostics without writing.

Accepted rows become normal database row pages. Writable scalar, select-like, date, contact, place, and valid relation properties can import. Generated, computed, system, file, people, rollup, formula, unique-ID, and button values are skipped unless a dedicated safe conversion exists.

Invalid rows never write partial or broken property state.

## Markdown export

Markdown export renders ordered active blocks, safe rich text, supported mentions, equations, headings, lists, to-dos, toggles, callouts, quotes, code, dividers, simple tables, and media references. Comments are optional and omit local read state.

- Text is escaped so it never becomes raw HTML. Link destinations are percent-encoded.
- Web references and rich text links become Markdown links only for the schemes their blocks accept with an explicit scheme. Anything else is plain text with a note. HTML export applies the same rule to web references.
- Media blocks link only to `http` or `https` URLs and to `ganbaru-asset:` references, which carry a note. Any other reference, including a file upload, becomes the block's bracketed label with a note.

Markdown cannot represent every page, database, layout, color, asset, upload, or unsupported block without loss. Diagnostics list those approximations and omissions. The output can always be regenerated from SQLite.

## HTML export

HTML export produces a readable static archive: page files, shared styling, a manifest, optional subpages, optional managed assets, comments, and database view manifests.

- Local Notes links target included exported pages.
- Assets are copied only when requested and available. The source must be a regular file in a managed Notes asset folder, reached without symlinks, whose bytes still match the recorded size and digest. Any other asset is left out with a warning.
- Media blocks link only to included assets and to `http` or `https` URLs. Any other reference renders as the block's label with a warning.
- Every page carries a Content Security Policy that refuses scripts, plugins, and a base URL, so an exported file runs no code.
- Database views export readable row data and settings. They do not claim to be an interactive database runtime.

## CSV database export

Current-view export applies the active table properties, filters, and sorts. Full-data export includes all active rows and current properties without view hiding.

Headers are deterministic. Cells use readable plain text, including available relation titles and computed output.

In the saved file, a text cell or header that starts with `=`, `+`, `-`, `@`, tab, or carriage return gets a leading `'`. Spreadsheets then show it as text instead of running a formula. Number properties and plain numbers such as `-12.5` stay unchanged. The agent bridge reads the exact text.

Structured values that cannot round-trip through CSV produce warnings. CSV is never presented as a complete database backup.

## JSON graph export

JSON graph export is a local diagnostic and backup-oriented snapshot of the Notes SQLite graph. It includes a schema version, applied migration context, object counts, warnings, and selected canonical families.

- Callers can include or omit rebuildable indexes, history, templates, and local UI state.
- JSON columns export as JSON values, not encoded strings.
- FTS shadow tables are omitted.
- Managed asset metadata and references can be included. Binary files stay outside the JSON and produce a clear warning.

## Agent bridge export

Agent bridge export creates deterministic readable Markdown for an explicitly selected Notes page and approved related context. It can include subpages, backlinks, database views, project tasks, and comments by effective access. Backlinks follow the visibility of the backlinks panel, so trashed or archived sources are left out.

The output starts with a source-of-truth warning. It creates no canonical export rows and embeds no managed asset bytes. It never includes restricted page names, counts, backlinks, rows, comments, tasks, or derived facts only because they share a project.

This bridge is the current agent-readable Notes export. It is not the planned external `ganbaru` CLI, and it does not authorize internal coding-agent access by itself.

## Round-trip diagnostics

Transfer surfaces report object counts and categorized outcomes: preserved, approximated, skipped, unsupported, warning, and error. Diagnostics can point to safe source lines, object IDs, paths inside the selected root, CSV rows, or local Notes targets.

Links in diagnostics are for convenience only. They never make the source file, folder, archive, CSV, JSON, or derivative output authoritative.

## Structure fidelity

Markdown and HTML transfers keep all six heading levels. HTML body headings use the matching `h1` through `h6` elements and do not shift below the page title. Deep headings are neither flattened nor emitted as an invalid `h7`.

Explicit text indentation stays in graph export, shows as relative margins in HTML, and becomes leading spaces in Markdown. Markdown readers may treat deep indentation as code. Indentation beyond the bounded whitespace budget produces a diagnostic and keeps the text.

HTML and Markdown exports omit page cover appearance and report `page_cover_omitted`. Graph export keeps the editable cover descriptor. See [Page covers](page-covers.md#persistence-and-transfer).
