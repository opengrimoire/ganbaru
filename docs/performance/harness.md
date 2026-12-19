# Benchmark harness

The benchmark harness takes deterministic, comparable performance measurements inside the desktop app, from a developer-visible entry. Manual timing and one-off RAM snapshots are too noisy for decisions across builds. This doc also owns the headless tools that measure seeded vaults: release app runs, the stability probe, action contracts, and the scale guards.

Harness v1 (`HARNESS_VERSION = "1"`, dense dataset `v1`) is the current recorded baseline since the 2026-05-12 reset. It runs scenarios against an isolated benchmark database and records only the measurement each scenario needs. It shows readable summary tables and copies normalized Markdown for [performance records](results.md). Startup and idle memory run both dense datasets, `dense-v1-r1y-s1-d1` and `dense-v1-r10y-s1-d1`. Practical user-window scenarios run only `dense-v1-r1y-s1-d1`.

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

- The harness deletes the benchmark database and its sidecars before a run starts. It deletes them again when the summary closes, the run is cancelled, or it detects stale state.
- At boot, the frontend asks Rust to select the benchmark database when a fresh `vaultMode: "benchmark"` pending state matches the harness and dataset versions.
- Rust accepts only when the state file names a pending relaunch. It keeps the selection for the process lifetime and refuses benchmark fixture writes in any other process.
- The app restarts after teardown, so the Rust database layer returns to the real user database.
- The harness discards stale state when the harness or dataset version changed, the total run TTL expired, or nothing claimed a pending restart within its short TTL.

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

A benchmark boot loads exactly one calendar window. Otherwise memory rows would include the user's current week as well as the scenario window. When a pending pass exists, the app opens the benchmark database and skips the normal current-week load; the scenario setup loads the anchor window itself. Running, stale, invalid, or missing state falls back to the normal boot on the user's real database.

The anchor is the user's local date when they confirm the run. The harness persists it as `anchorDate`, keeps it through every restart, and copies it into run metadata. A suite that crosses midnight therefore uses one anchor. The real date keeps the temporal context realistic: anchor-day events are today, and earlier rows are past history. Event counts vary slightly with leap years, so the anchor is recorded.

## Suite state machine

Single-scenario runs and suite runs use the same state file. Suite runs add a queue and the accumulated results. The app restarts between passes, so each pass starts in a fresh process.

1. **Start:** the user confirms a run. The harness persists the local anchor date, prepares the benchmark database, writes `phase-a-pending`, and restarts.
2. **Phase A:** the app opens the empty isolated database and writes `phase-a-running`. It runs the baseline pass at the anchor, unless the scenario is dense-only. It then seeds `dense-v1-r1y-s1-d1` around the anchor, writes `phase-b-pending`, and restarts.
3. **Phase B:** the app opens the seeded database, writes `phase-b-running`, and runs the dense pass at the anchor. When the scenario has more dense datasets, it seeds the next one around the same anchor and restarts into `phase-b-pending` again.
4. **Next scenario:** when the suite has more scenarios, the harness prepares the database again and writes the next `phase-a-pending`, with the accumulated results and the same anchor.
5. **Summary:** after the last scenario, the harness tears down the database, clears the state, and shows the summary. `Return to your data` restarts the app.

For `startup`, each phase repeats its pending state until it has enough launch samples. The startup scenario records five process launches per dataset. Each relaunch exits the app, waits 10 seconds in a helper process, and opens Ganbaru again.

When the app boots in `phase-a-running` or `phase-b-running`, the previous process died during a pass. An interrupted pass is not comparable, so the app tears down the database, clears the state, and continues on the user's real database. Pending state carries `startedAt`, which caps the whole run, and `updatedAt`, which caps the restart gap. A failed relaunch therefore returns to the user's database quickly.

## Lazy loading

Normal startup must not import benchmark implementation code. The title bar loads only the benchmark status store, and the performance popover loads only scenario metadata from `registry.ts`. The runner, dense generator, scenario modules, and operation helpers load only when a user starts a benchmark or a pending state resumes. `registry.ts` is the boundary: it holds scenario metadata only and owns the dynamic imports.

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

- `calendar-nav` dispatches real `ArrowRight` key events. The benchmark thus follows the same held-navigation controller and readiness gate as a physical key hold.
- `calendar-panel-latency` runs 50 samples per action and opens many different visible events, so it does not measure a warm detail cache as the normal case.
- The Chat scenarios mount the direct thread timeline alone, in a fixed-size host over the app. The Chat workspace reaches a direct thread only through provider sessions, which the harness cannot start.
- `chat-timeline-scroll` scrolls a fixed distance toward the start every frame, so older pages load inside the measured window. It stops at the start or at the end of the workload window.
- `chat-stream-flood` runs `benchmark_replay_chat_stream`, which feeds the flood at a fixed pace through the production ingest, emit, and idle flush path. The scenario forwards each `chat://change` notification to the store as the workspace does. It measures refresh read sizes through the timeline read observer, because the perf log ring buffer is too short for a flood.

## Dense calendar dataset

`dense-v1` is deterministic for a given anchor date. It covers the half-open range from `anchor - yearRadius` to `anchor + yearRadius`. It has no recurrence on purpose, so it isolates dense visible windows and long non-recurring history.

- Every day has `stackCount` one-hour timed events at each hour from `00:00` through `23:00`, plus three all-day events.
- Timed events use the adaptive Pomodoro preset: 40-minute focus, 5-minute short break, and 10-minute long break.
- Detail profile `d1` gives timed and all-day events realistic metadata: descriptions, alarms, locations, categories, organizers, attendees, and extended properties. Colors cycle through every palette slot.
- Timed events before the anchor day get completed Pomodoro runs and segments, which the native seeder writes.
- Source UIDs do not include the year radius. Seeding the 10-year dataset after the 1-year dataset therefore adds only the outer years.

Week-view scenarios load the visible Monday to Sunday week plus one day on each side, which matches the calendar store's real render window. With `s1-d1`, that is 216 timed and 27 all-day rows. After dense rows are recorded, any generator change requires a new dense dataset version and a new row series.

## Output format

The overlay shows a readable HTML summary. `Copy markdown` copies one canonical block for the suite:

- A header with the unresolved `YYYY-MM-DD-ID` run placeholder. When you record, replace `-ID` with the next zero-padded suffix for that date.
- One `Run metadata` table with run id, harness, anchor date, build ref, platform, and notes. It is the only generated table with a `Notes` column.
- One section per recorded scenario, with only its canonical table: launch statistics for startup, `Min`, `Max`, and `End` rows for memory, and repeated latency rows for interaction and operation scenarios.

The screen shows diagnostics such as move counts, skipped ticks, raw averages, and smaller import runs, but the copy leaves them out. A future comparable detail becomes a typed column, not a generic note.

- `Launch median ms` measures from Rust process start to `boot.usable-paint`, when calendar data has loaded and rendered a frame.
- The 10-second closed-process cooldown reduces cache bias from an instant relaunch. It does not pretend to be a first launch after reboot.
- `buildRef` combines the app version and the short git commit, with `-dirty` for a dirty worktree.
- The platform label comes from the native memory report.

## Seeded vaults

App runs, the stability probe, action contracts, and the scale guards measure deterministic seeded vaults instead of `benchmark.sqlite`. `apps/client/src-tauri/app/src/benchmark/seeded_vault.rs` builds three profiles from a fixed seed and anchor date:

- `tiny`: a few rows of everything. It builds in under a second for the normal test gate.
- `y1`: one heavy all-day user after a year.
- `y4`: exactly four times `y1` in every growing dimension, over four years. Visible windows hold the same rows, and only the totals grow.

Both full profiles also hold the same fixed large objects: a 5,000-task project, 5,000-block pages, 2,000-row databases, and a 500-message channel. An action on them shows how surrounding growth affects one object. A seeded vault is its database only, without managed files or working folders.

The seeder builds `y1` and `y4` once into `target/seeded-vaults/` and reuses them by file copy. The cache key holds the seeder version, the migration set, the profile, the shape, the anchor, and the seed. For an entry of an older migration set, the seeder applies the missing migrations instead of seeding again. `pnpm -w run seed:vault -- <tiny | y1 | y4> <path>` writes a seeded vault folder that a release build opens as a normal vault.

## Release app runs on a headless machine

`apps/client/scripts/validation/app-run.mjs` measures a release binary without a display or a person. It measures:

- Launch to usable paint.
- Memory of the main, web, and network processes after launch, after a tour, and after an idle window.
- Calendar memory kept after held week steps.
- Idle CPU, voluntary context switches, and SQLite WAL bytes.

### Builds and locks

- The script does not take the build lock itself. Start every app run whose numbers you record under the machine's build lock, so no Cargo, Vitest, or Turbo work runs beside it. A trial run needs no lock, but its times are then not comparable.
- The last rows of the table hold the load before the launch and the CPU cores that other processes kept busy during it. When those are high, the run was disturbed; do not record its times.
- Record only numbers from `--commit <commit>`. It builds a clean checkout in a separate worktree and target folder. `--binary <path>` measures an existing build whose source the script cannot know.
- `--baseline <commit>` builds a second commit the same way and runs both back to back.
- The script deletes the worktree and target folder when the run ends, also on failure.
- The binary stays under `--binaries` (default `~/.cache/ganbaru-targets/app-run-binaries/<commit>/`) with a manifest of its commit and SHA-256. A second run on the same commit skips the build when both match, and refuses the folder otherwise. Delete the folder after you record the numbers.
- `--profile empty,y4` opens both vaults with the same build and adds the launch ratio between them.

### Isolation

- Each repeat gets a throwaway home with every XDG and documents folder inside it. It also gets a private D-Bus session bus that listens only there, and a throwaway `gnome-keyring-daemon` that serves secrets on that bus alone and ends with the run.
- The run has no system bus, uses `PATH=/usr/bin:/bin` so user-installed provider CLIs stay out of reach, and inherits no environment. A device preference switches off automatic update checks.
- `--strace` proves the isolation before any number is recorded. It traces the first launch of each build and one whole run per build and profile; both stay out of the table. `--repeats 0 --strace` runs only this proof.
- The proof stops the script when a connect, bind, listen, send, or accept reaches anything other than loopback, a Unix socket in the run folder, or the two local name services that the private bus daemon asks for its own user (`/var/run/nscd/socket` and `/run/systemd/userdb/io.systemd.DynamicUser`).
- Any socket of the person's own session, such as the bus or keyring under `/run/user`, also fails the proof. A run on a measured vault must show the kernel refusing the app's LAN sync listener, and a listener that opened fails the proof. The error names the tour step of each call.

### Display

The app draws on GTK's Broadway backend: `broadwayd` bound to 127.0.0.1 with `GDK_BACKEND=broadway`. The release app starts on it with its WebKit web and network processes, and it needs no package beyond GTK.

- Every run draws in a 1920 by 1080 window at 96 dpi and scale 1. A page that reports any other window fails the run.
- Broadway sends no resize event, so on every launch the app waits its full 750 ms limit for one before it shows the page.
- GL is not available, and WebKit renders in software. Paint timings are therefore comparable only between app runs, never with a desktop session.

### Tour trigger

The tour starts without a click. The script writes a one-shot request into the app config folder: harness version, token, measurement vault id, creation time, and plan. It passes the token in `GANBARU_BENCHMARK_APP_RUN`.

- Only with that variable set does the app inject the marker that loads the frontend driver.
- The native claim consumes the request. It refuses unless the token matches, the request is fresh, the plan is bounded, no in-app benchmark state exists, and the active vault carries the measurement vault id that `seed:vault` and the script write.
- A normal launch has neither the variable nor such a vault, so it can never start a run.
- The variable alone also skips the add device and feature tour screens, so the shell mounts as it does for a returning user.

### What the tour measures

- App runs measure the throwaway measurement vault, not `benchmark.sqlite`, because the point is the real startup path on seeded data.
- Each build first opens the vault once outside the table, and the repeats use copies of the result. Otherwise database creation and migrations would count in every launch, above all on the empty vault.
- The driver never writes fixtures. It only navigates, opens and closes panels and Settings sections through their shortcuts and stores, and holds Calendar's next-week key.
- `TOUR_EXCLUSIONS` in `apps/client/src/lib/benchmark/app-run/plan.ts` lists every surface the tour leaves out, with its reason. Settings > Profile is one: its contact card starts the LAN sync listener on every address and looks up the routed source address.
- The output lists each tour step that changed no element count under the table. The first one, Calendar, is the view the shell opens on.
- Memory is `Pss` plus `SwapPss`, so memory that the kernel swapped out never looks freed.
- A second table splits every checkpoint by process and into anonymous, file, shared, and swapped memory. The checkpoints are: after launch, after each main view opened once, around the held week steps, after opening up to `--visited-items` projects, Notes pages, and Chat channels (one per project), after the tour, and after the idle window. A vault with fewer rows opens all of them, and the table names how many.
- `--rounds <n>` repeats the whole round of use and waits a fixed time after each. From round 3 on, it prints the memory each round added, as the slope over the run's rounds beside the change between two rounds. A cache that filled once stops adding by then, while growth on every use does not.
- Every round opens the same rows, so a round adds no content that the round before did not load. WebKitGTK exposes no JavaScript heap size to the page or the app, so the anonymous memory of the web process is the closest signal.

### LAN sync listener

App runs measure with the LAN sync listener off, so idle CPU and memory exclude it in every column. The idle ledger covers the listener's idle cost.

The app starts the listener at launch when the vault has enrolled devices, a pending transfer, or a person identity. Every measured vault has an identity, because the person who uses the app authors its own messages and project history. The script therefore holds the installed app's LAN sync port on 127.0.0.1 for its whole life, so the kernel refuses the app's own listener, and the app logs the refusal. Without the listener, the app neither announces itself nor looks up its network addresses. Only one app run can hold the port, and the script stops with a message when anything else holds it.

### Failures

- A run fails when Notes or Chat shows an error or keeps loading, or when either holds no rows on a seeded vault. Both views need the person identity, and an element count alone cannot tell an error from a loaded view.
- A run also fails when held Calendar navigation stops early, or when a project, page, or channel does not open.
- `--allow-failed-views calendar,chat` accepts the errors of views that the measured commit cannot use on that vault. The run finishes the tour and lists every error under the table. It marks every column with numbers from such a run as `PARTIAL`, because memory without a loaded view is not the memory of the full app. Such a run proves the identity only through an identity view that the flag does not name.
- The first open fails when it leaves the vault without an identity.
- The script retries a launch that never reaches usable paint, at most three times per open. The failure stays in the result: the failed count stands beside the launch time, each failure is listed, and the script exits with an error code.

## Stability probe and window scenarios

`apps/client/scripts/validation/stability-probe.mjs` stands in for a person who watches for content that pops in. `build --work <folder>` compiles the development binary and both frontends. `run --work <folder>` opens every surface of the desktop and Android shells on a seeded vault, with the same throwaway folders, buses, and held sync port as an app run. `--surface <id>,<id>` limits the run to the surfaces a change touches. Every command holds the build lock. The reference and all later runs use a development-profile binary, because it builds fastest and the counts come from the frontend.

- For each surface, the probe takes the box of every visible element in the first animation frame that shows it and in the 60 frames after it. It counts the elements that appear late, move or resize, or disappear, and the last frame that changed.
- Frames are counted by index, never by time, so a slow machine draws later but counts the same.
- For the launch, the probe reads the state before the shell at probe start, because the hidden main window draws no frame until the shell mounts.
- Element counts depend on when an answer lands between two frames, so a busy machine can report more. The probe tries a surface above the reference again, up to three launches, and fails it only when every launch exceeds the reference.
- `stability-reference.json` beside the script holds the counts of one run at the baseline commit. For each surface that changed in the second half of its frames or had a problem, it holds the maximum of three runs.
- `run` exits 2 when a surface exceeds its element counts, or exceeds its frame counts by more than two frames. A change may lower a count and never raise one.
- Only a clean checkout can write the reference. The reference compares only with the same vault contents, window size, and clock.
- The reference lists under `unstable` each surface it cannot compare, with the reason. `STREAMING_ALLOWLIST` names content that streams by design, with its reason. A seeded vault streams nothing, so the list is empty.
- The window's clock starts at a fixed date inside the seeded span. Native code keeps the real clock.
- The Android shell runs in a phone-sized frame of the same WebKit window over the desktop backend, with fixtures that answer Android's own commands. It shows the shell's layout shifts and says nothing about Android's Chromium web view or its speed. The results list the commands that the backend refuses there.

`scenarios --work <folder> --runs 3` times what only a real window can show: each main view away and back, ten toggles of Quick notes and Music, typing 200 characters in the 5,000-block page, and scrolling the 5,000-task List and toggling tasks. It writes to the launch's throwaway vault copy and compares nothing. The times come from a development binary with software rendering, so they compare only with other scenario runs on the same machine.

## Action contracts

`pnpm -w run action-contracts -- run <tiny | y1 | y4> [label] [action]` performs the registered user actions, or only the named one, on a private copy of a seeded vault. Each action makes the same backend calls that the frontend makes for it. The run writes these values to `target/action-contracts/`: statements, rows fetched, write transactions, SQLite steps, database bytes read, response bytes and rows, and the median time. `pnpm -w run action-contracts -- compare` prints `y1` against `y4` with the ratio per action. Given two reports of one profile, it checks that their counts match.

- SQLite steps judge growth, because they cover rows that a statement reads and discards, and they do not measure time. Rows fetched alone miss a scan that returns one row.
- Statements, rows, write transactions, and response sizes must repeat exactly. A step count that moves by at most 0.01 percent prints as a note.
- The seeder plans almost nothing after its last day. The Android notification reconcile therefore first creates 1,000 future events with a reminder each, through the product's save path, on every full profile alike. It runs last, so no other action sees them.
- Database bytes read start from an empty page cache in every call. They are the page data that the call brings into memory or pushes through it, not the size of its rows. A repeated run may differ by a few pages, because rows get random ids. Only Linux reports them.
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
