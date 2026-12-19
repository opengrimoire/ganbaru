# Hot SQLite query plans

Latency-sensitive reads have EXPLAIN QUERY PLAN tests against the fully migrated schema. An exact production query justifies an index. A wish to index every foreign key does not.

## Centrally asserted plans

The ganbaru-db query-plan test protects these reads:

| Domain | Production read | Expected access path |
| --- | --- | --- |
| Projects | Task counts by status within one project | idx_project_tasks_project_status |
| Projects | Dependencies from one blocked task | idx_project_task_dependencies_blocked |
| Notes | Active sidebar pages in display order | idx_notes_pages_active |
| Notes | Visible child blocks under one parent | idx_notes_blocks_parent_block |
| Distraction blocker | Usage samples over a local-date window in source order | idx_distractions_usage_samples_date_source |
| Pomodoro | Open run lookup | idx_pomodoro_runs_open |
| Pomodoro | Active segment lookup | idx_pomodoro_segments_active |
| Quick notes | Active notes in pin and manual order | idx_quick_notes_active |
| Quick notes | Active notes for one tag in display order | idx_quick_notes_tag_active |

A test fails when the planner falls back to a full table scan or an avoidable temporary sort where the named index should serve the predicate and order.

## Domain-owned plan tests

Some hot reads have a specialized SQL shape, so the test sits beside the domain query:

- Calendar read tests assert window overlap, notification hydration, exceptions, additional dates, overrides, attendees, and related import reads.
- Notes search tests assert full-text keyset paging. Database row-window reads also assert indexed filtering and ordering.
- Music library review uses idx_music_library_items_review.
- Ordered music playlist membership uses idx_music_playlist_memberships_order.
- Native Music checkpoint reads use the primary-key autoindex on music_session_checkpoints.device_id.

The hot query registry of the [scale guards](../../performance/harness.md#scale-guards) runs the statements of hot Calendar, Focus, Notes, Projects, Chat, Quick notes, and sync actions. It fails on any full scan of a table that grows with the vault, unless an entry accepts the scan with a reason. Migrations own the indexes of the registry; this page does not list them.

A query that is not on this page still needs review before it may scan. It can have a domain-local assertion or a registry entry, or its scale may not yet justify another index.

## Adding or changing an index

1. Capture the exact production predicate, join, and ordering.
2. Populate representative cardinality and selectivity where the planner choice depends on them.
3. Assert the useful access path with EXPLAIN QUERY PLAN.
4. Add the narrowest index that serves the read. Do not duplicate an equivalent prefix.
5. Measure write and storage cost for large or frequently updated tables.
6. Add a new migration. Never rewrite the baseline or an applied migration.
7. Update this page only when the read belongs in the durable hot-path index.

Check the index name instead of the complete planner string when that is sufficient. SQLite can change its planner wording without a performance regression.
