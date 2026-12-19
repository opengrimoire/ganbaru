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

Markdown import creates a new page with normal blocks. It supports heading levels 1 through 6, paragraphs, safe inline links, lists, to-dos, quotes, dividers, fenced code, supported images, and simple tables. Safe frontmatter can provide a title. Unsafe or local file references and syntax that Notes cannot represent return diagnostics. Imported Markdown records provenance, but the source text is not kept as editable authority.

Markdown and HTML page imports accept up to 1,000 blocks. A table wider than 100 columns becomes an unsupported block with a note, and the import does not fail.

## HTML import

HTML import sanitizes before conversion. It supports common text formatting, heading levels 1 through 6, links, lists, checkbox items, quotes, preformatted code, dividers, callouts, toggles, simple tables, and explicitly kept HTTPS media.

Import removes and reports scripts, styles, event attributes, unsafe URLs, SVG, iframes, and unapproved embedded content. Local and relative media references need the managed import-file flow. A document nested more than 256 levels deep is rejected, so deep markup cannot exhaust the stack.

## Notion API import

Notion API import uses a user-provided integration token for the current request only. The token is never stored in SQLite, configuration, page payloads, comments, or diagnostics.

The adapter targets public Notion API version `2026-03-11`. It imports selected pages, block children, data-source schemas and rows, unresolved comments, and optional users. Users choose pages and data sources by ID or by Notion link. Every object ID must be a valid UUID, so no input can change the API path or query. Responses, pagination, and retries are bounded, and remote response bodies never appear in errors.

Limits:

- Each page or row body accepts up to 5,000 blocks.
- One import makes at most 50,000 API requests and fetches at most 100,000 blocks.
- After 20,000 comments, later comments are skipped with a note.

The user can stop a running import, and closing the dialog lets it finish in the background. A stop, or reaching a budget, keeps every source finished before it and skips the rest, with a note that names where it stopped.

Supported objects convert to local Notion-shaped contracts.

- A bookmark, embed, or link preview with a blocked URL scheme keeps its caption and loses only the URL, with a note.
- Unsupported blocks become visible placeholders.
- Unsupported properties degrade only through an explicit documented representation and a diagnostic.
- Provider-hosted file URLs and upload identities are not downloaded automatically.

## Notion export-folder import

The user chooses an already downloaded Notion export folder with the native folder picker. The webview cannot name the folder.

- The filesystem root, the home folder, any folder that contains the home folder, and folders inside the active vault are rejected. A broad selection cannot import unrelated documents.
- The scan has bounded depth and file counts. Reaching a budget stops the import with an error.
- The scan excludes hidden files, unsafe paths, symbolic links and Windows junctions, and special files. Each skipped link is reported.
- Files are read only when they resolve inside the chosen folder.

Markdown and HTML files reuse the importers above. Local links between exported files become local Notes targets where identity can be established. Local assets are copied only when the user turns on copying, which is off by default.

CSV files can rebuild data sources. The first column becomes the title, the other columns become compatible properties, and non-empty rows become row pages. A matching Markdown or HTML file can supply a row page body instead of creating a duplicate page.

Limits:

- Each exported page or row body accepts up to 5,000 blocks, as in Notion API import.
- One folder import accepts up to 500,000 blocks in total.
- A file that cannot be read or parsed, or that would pass the folder total, is skipped with a note. The rest of the folder imports.
- Copying local files stops with a note after about 1 GiB.

## CSV database import

CSV import into an existing data source runs a dry run first. The preview reports mapped and skipped columns, valid and invalid rows, and row-level diagnostics without writing.

Accepted rows become normal database row pages. Writable scalar, select-like, date, contact, place, and valid relation properties can import. Computed, system, file, people, and button values are skipped. Invalid rows never write partial property state.

## Markdown export

Markdown export renders active blocks, safe rich text, supported mentions, equations, headings, lists, to-dos, toggles, callouts, quotes, code, dividers, simple tables, and media references. Comments are optional and omit local read state.

- Text is escaped so it never becomes raw HTML.
- Links and media references keep only safe schemes. Anything else becomes plain text or the block's label, with a note.

Markdown cannot represent every page, database, layout, color, asset, upload, or unsupported block without loss. Diagnostics list those approximations and omissions. The output can always be regenerated from SQLite.

## HTML export

HTML export produces a readable static archive: page files, shared styling, a manifest, optional subpages, optional managed assets, comments, and database view manifests.

- Local Notes links target included exported pages.
- Assets are copied only when requested, only from a managed Notes asset folder without following symbolic links, and only when the file still matches its recorded size and digest. Any other asset is left out with a warning.
- Media blocks link only to included assets and to `http` or `https` URLs.
- Every page carries a Content Security Policy that refuses scripts, so an exported file runs no code.
- Database views export readable row data and settings, not an interactive database.

## CSV database export

Current-view export applies the active table properties, filters, and sorts. Full-data export includes all active rows and current properties without view hiding. Cells use readable plain text, including relation titles and computed output.

A text cell or header that starts with `=`, `+`, `-`, `@`, tab, or carriage return gets a leading `'`, so spreadsheets show it as text instead of running a formula. Numbers such as `-12.5` stay unchanged.

Structured values that cannot round-trip through CSV produce warnings. CSV is never presented as a complete database backup.

## JSON graph export

JSON graph export is a local diagnostic and backup-oriented snapshot of the Notes SQLite graph, with a schema version, object counts, and warnings. It can include or omit rebuildable indexes, history, templates, and local UI state. Asset files stay outside the JSON, with a warning.

## Agent bridge export

Agent bridge export creates readable Markdown for an explicitly selected Notes page and approved related context. It can include subpages, backlinks, database views, project tasks, and comments by effective access. Backlinks leave out trashed or archived sources.

The output starts with a source-of-truth warning and embeds no managed asset bytes. It never includes restricted page names, counts, backlinks, rows, comments, tasks, or derived facts only because they share a project.

This bridge is the current agent-readable Notes export. It is not the planned external `ganbaru` CLI, and it does not authorize internal coding-agent access by itself.

## Round-trip diagnostics

Transfer surfaces report object counts and categorized outcomes: preserved, approximated, skipped, unsupported, warning, and error. Diagnostics can point to safe source lines, object IDs, paths inside the selected root, CSV rows, or local Notes targets. These links never make a source file or output authoritative.

## Structure fidelity

Markdown and HTML transfers keep all six heading levels. HTML body headings use the matching `h1` through `h6` elements and do not shift below the page title.

Text indentation stays in graph export, shows as relative margins in HTML, and becomes leading spaces in Markdown. Markdown readers may treat deep indentation as code.

HTML and Markdown exports omit page covers with a note. Graph export keeps the cover. See [Page covers](page-covers.md#persistence-and-transfer).
