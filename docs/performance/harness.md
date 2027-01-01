# Benchmark harness

The benchmark harness takes deterministic, comparable performance measurements inside the desktop app, from a developer-visible entry. Manual timing and one-off RAM snapshots are too noisy for decisions across builds. This doc also owns the headless tools that measure seeded vaults: release app runs, the stability probe, action contracts, and the scale guards.

Harness v1 (`HARNESS_VERSION = "1"`, dense dataset `v1`) is the current recorded baseline since the 2026-05-12 reset. It runs scenarios against an isolated benchmark database and copies normalized Markdown for [performance records](results.md). Startup and idle memory run both dense datasets, `dense-v1-r1y-s1-d1` and `dense-v1-r10y-s1-d1`. Practical user-window scenarios run only `dense-v1-r1y-s1-d1`.

Harness and dataset versions are tied to recorded rows, not to local iteration. Do not bump `HARNESS_VERSION`, `DENSE_DATASET_VERSION`, `CHAT_TIMELINE_DATASET_VERSION`, or dense detail profile names until the current version has at least one recorded run. While you tune an unrecorded benchmark shape, edit the current version in place.

## User flow

1. Build and install a release package, then open the installed app.
2. Open diagnostics with `Ctrl + Shift + D` or the optional title-bar button.
3. Click `Run core benchmarks`, `Run backend benchmarks`, or `Run all benchmarks`. To run one scenario, expand its suite row.
4. Leave the app alone while the overlay runs. The app blocks its own close controls during a run.
5. Review the summary tables, then click `Copy markdown` and put the rows in the performance record.

The harness sends a desktop notification when it reaches the summary or error state.

## Data safety

The whole run uses the device-local `app_config_dir/benchmark.sqlite`. Benchmark passes never open the user's real database or Ganbaru folder.

- The harness deletes the benchmark database and its sidecars before a run starts, and again when the run ends, is cancelled, or when it detects stale state.
- Rust selects the benchmark database only when the state file names a pending relaunch that matches the harness and dataset versions. It refuses benchmark fixture writes in any other process.
- The app restarts after teardown, so the Rust database layer returns to the real user database.
- The harness discards stale state when a version changed, the total run time limit expired, or nothing claimed a pending restart in time.

## Measurement kinds and dataset ids

Each scenario declares one primary measurement kind, so it does not spend time on unrelated waits:

| Kind | Captures | Memory observation |
|---|---|---|
| `startup` | Repeated process launches to usable calendar paint after a closed-process cooldown | No |
| `idle-memory` | Min, max, and end memory during the idle observation window | Yes |
| `stress-memory` | Min, max, and end memory after the fixed user action | Yes |
| `interaction-latency` | Repeated UI action timings | No |
| `operation-latency` | Repeated or single operation timings | No |

Memory scenarios capture one sample per second for 30 seconds. A failed sample is a harness failure, not a reportable `n/a` row.

Result tables use compact dataset ids, never prose labels:

| Pattern | Meaning |
|---|---|
| `base-N` | The benchmark database after scenario setup and before dense seeding, with `N` calendar events at measurement start. |
| `dense-vX-rYy-sZ-dP` | Dense dataset version `vX`, `Y` years before and after the run anchor date, `Z` overlapping timed events at each hourly start, and detail profile `dP`. |
| `chat-vX-tN` | Chat timeline dataset version `vX` with one settled thread of `N` timeline rows: 40 percent assistant messages with mixed Markdown, 50 percent tool activities, and 10 percent plans. |
| `chat-vX-flood` | Chat timeline dataset version `vX` with one empty thread that the stream flood replay fills with a 2 MiB command output in 4 KiB deltas plus 2000 assistant text deltas. |

## Boot path and anchor date

A benchmark boot loads exactly one calendar window, so memory rows do not include the user's current week. Running, stale, invalid, or missing state falls back to the normal boot on the user's real database.

The anchor is the user's local date when they confirm the run. The harness keeps it through every restart and records it in run metadata, so a suite that crosses midnight uses one anchor. Anchor-day events are today, and earlier rows are past history. Event counts vary slightly with leap years, so the anchor is recorded.

## Suite state machine

Single-scenario runs and suite runs use the same state file. Suite runs add a queue and the accumulated results. The app restarts between passes, so each pass starts in a fresh process.

1. **Start:** the user confirms a run. The harness persists the local anchor date, prepares the benchmark database, writes `phase-a-pending`, and restarts.
2. **Phase A:** the app opens the empty isolated database and writes `phase-a-running`. It runs the baseline pass at the anchor, unless the scenario is dense-only. It then seeds `dense-v1-r1y-s1-d1` around the anchor, writes `phase-b-pending`, and restarts.
3. **Phase B:** the app opens the seeded database, writes `phase-b-running`, and runs the dense pass at the anchor. When the scenario has more dense datasets, it seeds the next one around the same anchor and restarts into `phase-b-pending` again.
4. **Next scenario:** when the suite has more scenarios, the harness prepares the database again and writes the next `phase-a-pending`, with the accumulated results and the same anchor.
5. **Summary:** after the last scenario, the harness tears down the database, clears the state, and shows the summary. `Return to your data` restarts the app.

The startup scenario records five process launches per dataset. Each relaunch exits the app, waits 10 seconds in a helper process, and opens Ganbaru again.

When the app boots in `phase-a-running` or `phase-b-running`, the previous process died during a pass. An interrupted pass is not comparable, so the app tears down the database, clears the state, and continues on the user's real database.

## Lazy loading

Normal startup must not import benchmark implementation code. `registry.ts` is the boundary: it holds scenario metadata only and owns the dynamic imports. The runner, dense generator, scenario modules, and operation helpers load only when a user starts a benchmark or a pending state resumes.

## Scenario contract

Each scenario has light metadata in `registry.ts` and one executable module that implements `BenchmarkScenario` from `types.ts` (`setup`, `runWorkload`, `seed`, `cleanup`). Rules:

- Metadata must not import scenario modules, stores, dense generators, or operation helpers.
- `setup()` puts the app in the same deterministic starting state for every pass.
- Calendar scenarios use `context.anchorDate`, never a fixed date or a fresh `new Date()`.
- `runWorkload()` performs the measured action and honors the abort signal. Fixed-window workloads stay alive for `workload.durationMs`.
- Metrics are scalar and not sensitive. Never record titles, notes, URLs, or other user content.
- `seed()` writes only to the isolated benchmark database. `cleanup()` is usually a no-op, because the harness deletes the database after the run.

## Registered scenarios

| Suite | Scenarios | Purpose |
|---|---|---|
| Core benchmarks | `startup-boot`, `idle-memory`, `calendar-nav`, `calendar-panel-latency` | User-perceived startup, memory, and interaction latency |
| Backend benchmarks | `calendar-import-ops` | Rust-backed calendar import latency |
| Chat benchmarks | `chat-timeline-scroll`, `chat-stream-flood` | Chat timeline scrolling and live streaming |
| All benchmarks | Core, backend, and Chat | Complete release baseline or broad refactor validation |

| Scenario | Datasets | Primary measurement |
|---|---|---|
| `startup-boot` | Baseline plus both dense datasets | Repeated launch to usable calendar paint |
| `idle-memory` | Baseline plus both dense datasets | Anchored week idle RAM |
| `calendar-nav` | Practical dense only | Memory after a real 3-second held right-arrow navigation in week view |
| `calendar-panel-latency` | Practical dense only | Panel open latency for existing-event and create actions |
| `calendar-import-ops` | Practical dense only | Rust-backed 1000-event import add and update latency |
| `chat-timeline-scroll` | `chat-v1-t5000` only | Frame time median and P95 plus frames over the 16.7 ms and 8.3 ms budgets while scrolling from the newest row toward the start |
| `chat-stream-flood` | `chat-v1-flood` only | Change notifications per second, mean and maximum bytes per refresh read, total replay time, and frame time during the replay |

- `calendar-nav` dispatches real `ArrowRight` key events, so it follows the same path as a physical key hold.
- `calendar-panel-latency` runs 50 samples per action on many different events, so it does not measure a warm detail cache as the normal case.
- The Chat scenarios mount the direct thread timeline alone, because the harness cannot start the provider sessions that the Chat workspace needs.
- `chat-timeline-scroll` scrolls a fixed distance per frame, so older pages load inside the measured window.
- `chat-stream-flood` feeds the flood at a fixed pace through the production ingest, emit, and idle flush path.

## Dense calendar dataset

`dense-v1` is deterministic for a given anchor date. It covers the half-open range from `anchor - yearRadius` to `anchor + yearRadius`. It has no recurrence on purpose, so it isolates dense visible windows and long non-recurring history.

- Every day has `stackCount` one-hour timed events at each hour from `00:00` through `23:00`, plus three all-day events.
- Timed events use the adaptive Pomodoro preset: 40-minute focus, 5-minute short break, and 10-minute long break.
- Detail profile `d1` gives events realistic metadata: descriptions, alarms, locations, categories, organizers, attendees, and extended properties. Colors cycle through every palette slot.
- Timed events before the anchor day get completed Pomodoro runs and segments.
- Seeding the 10-year dataset after the 1-year dataset adds only the outer years.

Week-view scenarios load the visible week plus one day on each side, as the calendar store does. With `s1-d1`, that is 216 timed and 27 all-day rows. After dense rows are recorded, any generator change requires a new dense dataset version and a new row series.

## Output format

The overlay shows a readable HTML summary. `Copy markdown` copies one canonical block for the suite:

- A header with the unresolved `YYYY-MM-DD-ID` run placeholder. When you record, replace `-ID` with the next zero-padded suffix for that date.
- One `Run metadata` table with run id, harness, anchor date, build ref, platform, and notes. It is the only generated table with a `Notes` column.
- One section per recorded scenario, with only its canonical table: launch statistics for startup, `Min`, `Max`, and `End` rows for memory, and repeated latency rows for interaction and operation scenarios.

On-screen diagnostics stay out of the copy. A future comparable detail becomes a typed column, not a generic note.

- `Launch median ms` measures from Rust process start to `boot.usable-paint`, when calendar data has loaded and rendered a frame.
- The 10-second closed-process cooldown reduces cache bias from an instant relaunch. It does not pretend to be a first launch after reboot.
- `buildRef` combines the app version and the short git commit, with `-dirty` for a dirty worktree.

## Seeded vaults

App runs, the stability probe, action contracts, and the scale guards measure deterministic seeded vaults instead of `benchmark.sqlite`. `apps/client/src-tauri/app/src/benchmark/seeded_vault.rs` builds three profiles from a fixed seed and anchor date:

- `tiny`: a few rows of everything. It builds in under a second for the normal test gate.
- `y1`: one heavy all-day user after a year.
- `y4`: exactly four times `y1` in every growing dimension, over four years. Visible windows hold the same rows, and only the totals grow.

Both full profiles also hold the same fixed large objects: a 5,000-task project, 5,000-block pages, 2,000-row databases, and a 500-message channel. An action on them shows how surrounding growth affects one object. A seeded vault is its database only, without managed files or working folders.

The seeder caches `y1` and `y4` in `target/seeded-vaults/` and reuses them by file copy. `pnpm -w run seed:vault -- <tiny | y1 | y4> <path>` writes a seeded vault folder that a release build opens as a normal vault.

## Release app runs on a headless machine

`apps/client/scripts/validation/app-run.mjs` measures a release binary without a person, and without a display unless you ask for your own session. It measures:

- Launch to usable paint.
- Process start to the first drawn week.
- Memory of the main, web, and network processes after launch, after a tour, and after an idle window.
- Calendar memory kept after held week steps.
- Idle CPU, voluntary context switches, and SQLite WAL bytes.

### Builds and locks

- Start every app run whose numbers you record under the machine's build lock, so no Cargo, Vitest, or Turbo work runs beside it. The script does not take the lock itself. A trial run needs no lock, but its times are not comparable.
- The last rows of the table show the load before the launch and the cores that other processes kept busy. When those are high, do not record the run's times.
- Record only numbers from `--commit <commit>`. It builds a clean checkout in a separate worktree and target folder, and deletes both when the run ends, also on failure. `--binary <path>` measures an existing build whose source the script cannot know.
- `--baseline <commit>` builds a second commit the same way and runs both back to back.
- The binary stays under `--binaries` (default `~/.cache/ganbaru-targets/app-run-binaries/<commit>/`), with a manifest of its commit and SHA-256. A second run on the same commit skips the build when both match, and refuses the folder otherwise. Delete the folder after you record the numbers.
- `--app gpui` runs the GPUI app of `apps/desktop` in place of the Tauri app. It needs `--binary`, and a display other than Broadway. That app gets its vault as an argument, so the run skips the launch that writes an app state.
- `--profile empty,y4` opens both vaults with the same build and adds the launch ratio between them.

### Isolation

- Each repeat gets a throwaway home, a private D-Bus session bus, and a throwaway keyring. The run has no system bus, inherits no environment, and cannot reach user-installed provider CLIs. Automatic update checks are off.
- `--strace` proves the isolation before any number is recorded. It traces the first launch and one whole run per build and profile, outside the table. `--repeats 0 --strace` runs only this proof.
- The proof fails when the app reaches anything other than loopback, the run folder, or the local name services that the private bus needs. The socket of the selected display is allowed. Any other socket of the person's own session fails it, as does an open LAN sync listener.

### Display

`--display` selects where the app draws:

- `broadway` is the default. It is GTK's own headless display: `broadwayd` bound to 127.0.0.1. It needs no package beyond GTK, and only the Tauri app can draw on it.
- `xvfb` is a headless X11 display without a window manager. Every app can draw on it, so use it to compare two apps.
- `session` is the Wayland session of the person who runs the script. Use it for numbers with a real graphics card. It opens a visible window, and the app reaches that one socket of the session and nothing else.

The display changes what a number means:

- On a headless display, the window is 1920 by 1080 at 96 dpi and scale 1. An app that reports any other window fails the run. In a session, the session decides the size, and a run fails only without a real window.
- Compare only runs that used the same kind of display.
- On Broadway and Xvfb, apps render in software without a graphics card. Paint timings there are never comparable with a desktop session.
- Broadway sends no resize event, so on every launch the app waits its full 750 ms limit for one before it shows the page.

### Tour trigger

The tour starts without a click. The script writes a one-shot request into the app config folder and passes its token in `GANBARU_BENCHMARK_APP_RUN`.

- Only with that variable set does the app load the frontend driver.
- The app refuses the request unless the token matches, the request is fresh, the plan is bounded, no in-app benchmark state exists, and the active vault carries the measurement vault id that `seed:vault` and the script write.
- A normal launch has neither the variable nor such a vault, so it can never start a run.
- The variable also skips the add device and feature tour screens, so the shell mounts as it does for a returning user.

### What the tour measures

- App runs measure the throwaway measurement vault, not `benchmark.sqlite`, because the point is the real startup path on seeded data.
- Each build opens the vault once outside the table, and the repeats use copies of the result, so migrations do not count in every launch.
- The driver never writes fixtures. It only navigates, opens and closes panels and Settings sections, and holds Calendar's next-week key.
- `TOUR_EXCLUSIONS` in `apps/client/src/lib/benchmark/app-run/plan.ts` lists every surface the full tour leaves out, with its reason. Each report carries the list of its own tour.
- `--tour full` is the default and visits every main view, title bar panel, and Settings section.
- `--tour reduced` opens Calendar, Notes, Chat, and Projects, each with its first row, and no panel or Settings section. Use it to compare two apps, because every app can make it. After the views, both tours hold the week steps and visit the same rows.
- The plan, the request, and the report carry harness version 5. Both sides refuse another version or an unknown plan field.
- Launch to usable paint stays the time of `boot.usable-paint`. The report also carries `weekDrawnAtEpochMs`, the time of the first frame after the events of the current week were drawn. The script subtracts the start time of the process, and the result compares the startup of two apps. An app without a Calendar does not report it, and the row then has no value.
- Memory is `Pss` plus `SwapPss`, so memory that the kernel swapped out never looks freed.
- A second table splits every checkpoint by process and into anonymous, file, shared, and swapped memory. Checkpoints follow launch, each main view, the held week steps, the visited items, the tour, and the idle window.
- An app lists each surface that it does not have under `exclusions` in its report. The script marks the numbers as `PARTIAL` when a main view is missing.
- `--visited-items` sets how many projects, Notes pages, and Chat channels the tour opens. A vault with fewer rows opens all of them.
- `--rounds <n>` repeats the whole round of use. From round 3 on, it prints the memory each round added. A cache that filled once stops adding by then, while growth on every use does not.
- WebKitGTK exposes no JavaScript heap size, so the anonymous memory of the web process is the closest signal.

### LAN sync listener

App runs measure with the LAN sync listener off, so idle CPU and memory exclude it in every column. The idle ledger covers the listener's idle cost.

Every measured vault has a person identity, so the app would start the listener at launch. The script therefore holds the installed app's LAN sync port on 127.0.0.1 for its whole life, and the kernel refuses the app's own listener. Only one app run can hold the port, and the script stops with a message when anything else holds it.

### Failures

- A run fails when Notes or Chat shows an error or keeps loading, or when either holds no rows on a seeded vault.
- A run also fails when held Calendar navigation stops early, or when a project, page, or channel does not open.
- `--allow-failed-views calendar,chat` accepts the errors of views that the measured commit cannot use on that vault. The run lists every error under the table and marks its numbers as `PARTIAL`, because memory without a loaded view is not the memory of the full app.
- The first open fails when it leaves the vault without an identity.
- The script retries a launch that never reaches usable paint, at most three times per open. The failure stays in the result, and the script exits with an error code.

## Stability probe and window scenarios

`apps/client/scripts/validation/stability-probe.mjs` stands in for a person who watches for content that pops in. `build --work <folder>` compiles the development binary and both frontends. `run --work <folder>` opens every surface of the desktop and Android shells on a seeded vault, with the same isolation as an app run. `--surface <id>,<id>` limits the run to the surfaces a change touches. Every command holds the build lock. All runs use a development-profile binary, because it builds fastest and the counts come from the frontend.

- For each surface, the probe counts the visible elements that appear late, move or resize, or disappear over 61 animation frames, and the last frame that changed.
- Frames are counted by index, never by time, so a slow machine counts the same.
- A busy machine can report more. The probe tries a surface above the reference up to three launches, and fails it only when every launch exceeds the reference.
- `stability-reference.json` beside the script holds the reference counts at the baseline commit.
- `run` exits 2 when a surface exceeds its element counts, or exceeds its frame counts by more than two frames. A change may lower a count and never raise one.
- Only a clean checkout can write the reference. The reference compares only with the same vault contents, window size, and clock.
- The reference lists under `unstable` each surface it cannot compare, with the reason. `STREAMING_ALLOWLIST` names content that streams by design, with its reason.
- The window's clock starts at a fixed date inside the seeded span. Native code keeps the real clock.
- The Android shell runs in a phone-sized frame of the same WebKit window. It shows the shell's layout shifts and says nothing about Android's web view or its speed.

`scenarios --work <folder> --runs 3` times what only a real window can show: each main view away and back, ten toggles of Quick notes and Music, typing 200 characters in the 5,000-block page, and scrolling the 5,000-task List and toggling tasks. It writes to the launch's throwaway vault copy and compares nothing. The times compare only with other scenario runs on the same machine.

## Action contracts

`pnpm -w run action-contracts -- run <tiny | y1 | y4> [label] [action]` performs the registered user actions, or only the named one, on a private copy of a seeded vault. Each action makes the same backend calls that the frontend makes. The run writes statements, rows fetched, write transactions, SQLite steps, database bytes read, response sizes, and the median time to `target/action-contracts/`. `pnpm -w run action-contracts -- compare` prints `y1` against `y4` with the ratio per action. Given two reports of one profile, it checks that their counts match.

- SQLite steps judge growth, because they cover rows that a statement reads and discards. Rows fetched alone miss a scan that returns one row.
- Statements, rows, write transactions, and response sizes must repeat exactly. A step count that moves by at most 0.01 percent prints as a note.
- The Android notification reconcile first creates 1,000 future events with a reminder each, on every full profile alike, because the seeder plans almost nothing after its last day. It runs last, so no other action sees them.
- Database bytes read start from an empty page cache in every call and may differ by a few pages between runs. Only Linux reports them.
- Times come from a test build, so they compare only between reports of the same machine.
- A cost never fails the run. Plan regressions fail in the hot query registry instead.

## Scale guards

The scale guards in `apps/client/src-tauri/app/src/scale_guards/` are tests that fail when a cost starts to grow with the age of a vault. They judge by counts and plans, not by times.

- The plan guard (`crates/ganbaru-db/src/test_support/plan_guard.rs`) clears SQLite statistics, reads `EXPLAIN QUERY PLAN`, and reports every full scan of a table that grows with the vault. A plan then reflects the query and its indexes, not the row counts of small test data.
- The hot query registry runs the statements of hot backend actions on `tiny` and applies the plan guard to each. Every growing scan must match a registry entry: either accepted with a reason, or an expected failure that a scale step owns. Every entry must still match a scan.
- The growth registry lists every device-local table, in the vault or in a device store outside it, with the bound that keeps it from growing with age. It fails on an unlisted, stale, or replicated entry.
- The idle ledger drives each background owner through one simulated hour without input. It counts wakes, SQL statements, write transactions, processes, round trips, and events. None of them may grow with the vault. The ledger runs on `tiny` in the normal gate and on `y1` in an ignored test.

## Constraints

- Benchmarks are not CI. They need a real graphical environment, and WebKit or WebView2 garbage collection heuristics affect them.
- Compare runs on the same host, OS, WebView engine version, window state, and power mode.
- Do not interact with the app during a run.
- Benchmark rows are signals for comparison across builds, not claims about one user's real database.
