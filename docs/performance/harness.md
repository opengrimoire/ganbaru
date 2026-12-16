# Benchmark harness

The benchmark harness is a dev-visible mechanism inside the desktop app for taking deterministic, comparable performance measurements. It exists because manual timing and one-off RAM snapshots are too noisy for cross-build decisions.

Harness v1 (`HARNESS_VERSION = "1"`, dense dataset `v1`) is the current recorded baseline since the 2026-05-12 reset. It runs scenarios against an isolated benchmark database, records only the measurement each scenario needs, shows readable summary tables, and copies normalized Markdown for [performance records](results.md). Startup and idle memory run both dense datasets, `dense-v1-r1y-s1-d1` and `dense-v1-r10y-s1-d1`. Practical user-window scenarios run only `dense-v1-r1y-s1-d1`.

Harness and dataset versions are tied to recorded rows, not local iteration. Do not bump `HARNESS_VERSION`, `DENSE_DATASET_VERSION`, `CHAT_TIMELINE_DATASET_VERSION`, or dense detail profile names until the current version has at least one recorded run. While tuning an unrecorded benchmark shape, edit the current version in place.

## User flow

1. Build and install a release package, then open the installed app.
2. Open diagnostics with `Ctrl + Shift + D` or the optional title-bar button.
3. Click `Run core benchmarks`, `Run backend benchmarks`, or `Run all benchmarks`. Each suite row can also expand to run individual scenarios.
4. Leave the app alone while the overlay runs. In-app close affordances are blocked during a run.
5. Review the summary tables, then click `Copy markdown` and place the rows in the performance record.

The harness fires a desktop notification when it reaches the summary or error state.

## Data safety

The harness uses device-local `app_config_dir/benchmark.sqlite` for the whole run. The user's real database and Ganbaru folder are never opened during benchmark passes.

- The benchmark database and its sidecars are deleted before a run starts and when the summary closes, the run is cancelled, or stale state is detected.
- At boot the frontend asks Rust to select the benchmark database when a fresh `vaultMode: "benchmark"` pending state matches the harness and dataset versions. Rust accepts only when the state file names a pending relaunch, keeps the selection for the process lifetime, and refuses benchmark fixture writes in any other process.
- The app restarts after teardown so the Rust database layer returns to the real user database.
- Stale state is discarded when the harness or dataset version changed, the total run TTL expired, or a pending restart was not claimed within its short TTL.

## Measurement kinds and dataset ids

Each scenario declares one primary measurement kind so it does not spend time on unrelated waits:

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

A benchmark boot must load exactly one calendar window, or memory rows would include the user's current week as well as the scenario window. On boot, desktop startup reads the persisted benchmark state. When a pending pass exists, the app resolves the benchmark database, loads the overlay and runner, and skips the normal current-week hydration; the scenario setup loads the anchor window itself. Running, stale, invalid, or missing state falls back to the normal boot on the user's real database.

The anchor is the user's local date when they confirm the run. It is persisted as `anchorDate`, carried through every restart, and copied into run metadata, so a suite crossing midnight still uses one anchor. Using the real date keeps the temporal context realistic: anchor-day events are today, earlier rows are past history. Event counts vary slightly with leap years, which is why the anchor is recorded.

## Suite state machine

Single-scenario runs and suite runs use the same state file. Suite runs add a queue and accumulated results.

```text
idle
  user clicks Run on a scenario or suite
  user confirms
  resolve and persist the local anchor date
  prepare benchmark DB
  write phase-a-pending
  restart app

phase-a-pending
  open isolated empty DB
  skip normal current-week preload
  write phase-a-running
  run baseline pass at the persisted anchor, unless the scenario is dense-only
  for startup only, repeat phase-a-pending until enough launch samples exist
  seed dense-v1-r1y-s1-d1 around the persisted anchor
  write phase-b-pending
  restart app

phase-b-pending
  open isolated seeded DB
  skip normal current-week preload
  write phase-b-running
  run dense pass for the current dataset at the persisted anchor
  for startup only, repeat phase-b-pending until enough launch samples exist
  if the scenario has more dense datasets:
    seed the next dense dataset around the same anchor
    write phase-b-pending with completed dense results
    restart app
  if suite has more scenarios:
    prepare benchmark DB
    write next phase-a-pending with accumulated results and the same anchor
    restart app
  otherwise:
    teardown benchmark DB
    clear benchmark state
    show summary

summary
  user clicks Return to your data
  restart app

phase-a-running or phase-b-running on boot
  previous process was killed mid-pass
  teardown benchmark DB
  clear benchmark state
  continue on the user's real DB
```

The startup scenario records five process launches per dataset; each relaunch exits the app, waits 10 seconds in a helper process, then opens Ganbaru again. A pass interrupted by a killed process is not comparable, so the next boot discards it rather than resuming. Pending state carries `startedAt`, which caps the whole run, and `updatedAt`, which caps the restart gap, so a failed relaunch returns to the user's database quickly.

## Lazy loading

Normal startup must not import benchmark implementation code. The title bar loads only the benchmark status store, and the performance popover loads only scenario metadata. The runner, dense generator, scenario modules, and operation helpers load when a user starts a benchmark or when a pending state resumes. `registry.ts` is the boundary: `BENCHMARK_SCENARIOS` holds metadata only, and `loadScenarioById()` owns the dynamic imports.

## Scenario contract

Each scenario has dependency-light metadata in `registry.ts` and one executable module implementing `BenchmarkScenario` from `types.ts` (`setup`, `runWorkload`, `seed`, `cleanup`). Rules:

- Metadata must not import scenario modules, stores, dense generators, or operation helpers.
- `setup()` places the app in the same deterministic starting state for every pass.
- Calendar scenarios use `context.anchorDate`, never a fixed date or a fresh `new Date()`.
- `runWorkload()` performs the measured action and honors the abort signal. Fixed-window workloads stay alive for `workload.durationMs`.
- Metrics are scalar and non-sensitive. Never record titles, notes, URLs, or other user content.
- `seed()` writes only to the isolated benchmark database. `cleanup()` is usually a no-op because the database is deleted after the run.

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

`calendar-nav` dispatches real `ArrowRight` key events so the benchmark follows the same held-navigation controller and readiness gate as a physical key hold. `calendar-panel-latency` runs 50 samples per action and opens many different visible events, so a warmed detail cache is not measured as the normal case.

The Chat scenarios mount the direct thread timeline alone in a fixed-size host over the app and open the seeded thread through the Chat store, because the Chat workspace reaches a direct thread only through provider sessions the harness cannot start. `chat-timeline-scroll` scrolls a fixed distance toward the start every frame, so older pages load inside the measured window, and stops at the start or at the workload window. `chat-stream-flood` runs `benchmark_replay_chat_stream`, which feeds the flood through the production `ChatEventIngestor`, Tauri emitter, and idle flush driver at a fixed pace; the scenario forwards each `chat://change` notification to the store as the workspace does and measures refresh read sizes through the timeline read observer, since the perf log ring buffer is too short for a flood.

## Dense calendar dataset

`dense-v1` is deterministic for a given anchor date. It covers the half-open range from `anchor - yearRadius` to `anchor + yearRadius` and intentionally avoids recurrence, so it isolates dense visible windows and long non-recurring history.

- Every day has `stackCount` one-hour timed events at each hour from `00:00` through `23:00`, plus three all-day events.
- Timed events use the adaptive Pomodoro preset (40-minute focus, 5-minute short break, 10-minute long break).
- Detail profile `d1` gives timed and all-day events realistic metadata, including descriptions, alarms, locations, categories, organizers, attendees, and extended properties. Colors cycle through every palette slot.
- Timed events before the anchor day receive completed Pomodoro runs and segments, seeded natively by `benchmark/seed.rs`.
- Source UIDs do not include the year radius, so seeding the 10-year dataset after the 1-year dataset adds only the outer years.

Week-view scenarios load the visible Monday to Sunday week plus one day on each side, matching the calendar store's real render window. With `s1-d1` that is 216 timed and 27 all-day rows. After dense rows are recorded, any generator change requires a new dense dataset version and a fresh row series.

## Output format

The overlay renders a readable HTML summary, and `Copy markdown` copies one suite-level canonical block:

- A header with the unresolved `YYYY-MM-DD-ID` run placeholder. Replace `-ID` with the next zero-padded suffix for that date when recording.
- One `Run metadata` table with run id, harness, anchor date, build ref, platform, and notes. It is the only generated table with a `Notes` column.
- One section per recorded scenario, containing only its canonical table: launch statistics for startup, `Min`, `Max`, and `End` rows for memory, and repeated latency rows for interaction and operation scenarios.

Diagnostics such as move counts, skipped ticks, raw averages, and smaller import runs are shown on screen but not copied. A future comparable detail should become a typed column rather than a generic note.

`Launch median ms` measures Rust process start through `boot.usable-paint`, when calendar data has loaded and rendered a frame. The 10-second closed-process cooldown reduces instant-relaunch cache bias without pretending to be a first launch after reboot. `buildRef` combines the app version and short git commit, with `-dirty` for a dirty worktree. The platform label comes from the native memory report.

## Seeded vaults

App runs, the stability probe, action contracts, and the scale guards measure deterministic seeded vaults instead of `benchmark.sqlite`. `apps/client/src-tauri/app/src/benchmark/seeded_vault.rs` builds three profiles from a fixed seed and anchor date: `tiny`, a few rows of everything that builds in under a second for the normal test gate; `y1`, one heavy all-day user after a year; and `y4`, exactly four times `y1` in every growing dimension over four years, so visible windows hold the same rows and only the totals grow. Both full profiles also hold the same fixed large objects (a 5,000-task project, 5,000-block pages, 2,000-row databases, a 500-message channel), so an action on them shows how surrounding growth affects one object. A seeded vault is its database only, without managed files or working folders.

`y1` and `y4` are built once into `target/seeded-vaults/` and reused by file copy. The cache key holds the seeder version, the migration set, the profile, the shape, the anchor, and the seed; an entry of an older migration set is upgraded by applying the missing migrations rather than seeded again. `pnpm -w run seed:vault -- <tiny | y1 | y4> <path>` writes a seeded vault folder that a release build opens as a normal vault.

## Release app runs on a headless machine

`apps/client/scripts/validation/app-run.mjs` measures a release binary without a display or a person: launch to usable paint, memory of the main, web, and network processes after launch, after a tour, and after an idle window, Calendar memory kept after held week steps, and idle CPU, voluntary context switches, and SQLite WAL bytes. Take the build lock for a run whose numbers are recorded, so no Cargo, Vitest, or Turbo gate disturbs it; a trial run needs no lock, and its times are then not comparable.

Record only numbers from `--commit <commit>`, which builds a clean checkout in a separate worktree and target folder; `--binary <path>` measures an existing build whose source the script cannot know. `--baseline <commit>` builds a second commit the same way and runs both back to back. The worktree and target folder are deleted when the run ends, also on failure. The binary stays under `--binaries` (by default `~/.cache/ganbaru-targets/app-run-binaries/<commit>/`) with a manifest of its commit and SHA-256, so a second invocation on the same commit skips the build after both match and refuses the folder otherwise; delete the folder when the numbers are recorded. `--profile empty,y4` opens both vaults with the same build and adds the launch ratio between them.

- Each repeat gets a throwaway home with every XDG and documents folder inside it, a private D-Bus session bus listening only there, a throwaway `gnome-keyring-daemon` that serves secrets on that bus alone and ends with the run, no system bus, `PATH=/usr/bin:/bin` so user-installed provider CLIs stay out of reach, and an environment that inherits nothing. Automatic update checks are switched off through their device preference.
- `--strace` proves the isolation before any number is recorded: it traces the first launch of each build and one whole run per build and profile, both kept out of the table, and stops the script when a connect, bind, listen, send, or accept reaches anything but loopback, a Unix socket in the run folder, or the two local name services the private bus daemon asks for its own user (`/var/run/nscd/socket` and `/run/systemd/userdb/io.systemd.DynamicUser`). Every socket of the person's own session, such as the bus or keyring under `/run/user`, fails it too. A run on a measured vault must also show the kernel refusing the app's LAN sync listener, and a listener that opened fails it. The error names the tour step each call happened in. `--repeats 0 --strace` runs only this proof.
- The app draws on GTK's Broadway backend: `broadwayd` bound to 127.0.0.1 with `GDK_BACKEND=broadway`. Every run draws in a 1920 by 1080 window at 96 dpi and scale 1, which the script sets on the throwaway display and through a small GTK module it compiles into the run folder, and a page that reports any other window fails the run; since Broadway sends no resize event, the app waits its full 750 ms limit for one before it shows the page on every launch. It needs no package beyond GTK, and the release app starts on it with its WebKit web and network processes, so Xvfb and a probe page in a separate browser were not needed. GL is unavailable there and WebKit renders in software, which makes paint timings comparable only between app runs, never with a desktop session.
- The tour starts without a click. The script writes a one-shot request (harness version, token, measurement vault id, creation time, and plan) into the app config folder and passes the token in `GANBARU_BENCHMARK_APP_RUN`. Only with that variable set does the app inject the marker that loads the frontend driver, and the native claim consumes the request and then refuses unless the token matches, the request is fresh, the plan is bounded, no in-app benchmark state exists, and the active vault carries the measurement vault id that `seed:vault` and the script write. A normal launch has neither the variable nor such a vault, so it can never start a run. The variable alone also skips the add device and feature tour screens, so the shell mounts as it does for a returning user.
- App runs measure the throwaway measurement vault rather than `benchmark.sqlite`, because the point is the real startup path on seeded data. Each build first opens the vault once outside the table and the repeats use copies of the result, because creating the database and applying migrations would otherwise count in every launch, above all on the empty vault. The driver never writes fixtures; it only navigates, opens and closes panels and Settings sections through their shortcuts and stores, and holds Calendar's next-week key.
- `TOUR_EXCLUSIONS` in `apps/client/src/lib/benchmark/app-run/plan.ts` lists every surface the tour leaves out with its reason. Settings > Profile is one, because its contact card starts the LAN sync listener on every address and looks up the routed source address. A tour step that changed no element count is listed under the table; the first one, Calendar, is the view the shell opens on.
- Memory is `Pss` plus `SwapPss`, so memory the kernel swapped out never looks freed. A second table splits every checkpoint by process and into anonymous, file, shared, and swapped memory: after launch, after each main view opened once, around the held week steps, after opening up to `--visited-items` projects, Notes pages, and Chat channels (one per project), after the tour, and after the idle window. A vault with fewer rows opens all of them, and the table names how many.
- `--rounds <n>` repeats the whole round of use, waits a fixed time after each, and prints the memory each round added from round 3 on, as the slope over a run's rounds beside the change between two rounds. A cache that filled once stops adding by then, while growth on every use does not. Every round opens the same rows, so it adds no content the round before did not load. WebKitGTK exposes no JavaScript heap size to the page or the app, so the anonymous memory of the web process is the closest signal.
- App runs measure with the LAN sync listener off, so idle CPU and memory exclude it in every column; the idle ledger covers the listener's idle cost. The app starts the listener at launch when the vault has enrolled devices, a pending transfer, or a person identity, and every measured vault has an identity, because the author of its own messages and project history is the person using the app. The script therefore listens on the installed app's LAN sync port on 127.0.0.1 for its whole life. The kernel then refuses the app's own listener, which the app logs, and without it the app neither announces itself nor looks up its network addresses. Only one app run can hold the port, and the script stops with a message when anything else has it.
- A run fails when Notes or Chat shows an error or keeps loading, or when either holds no rows on a seeded vault, because both views need the person identity and an element count alone cannot tell an error from a loaded view. It also fails when held Calendar navigation stops early or a project, page, or channel does not open. `--allow-failed-views calendar,chat` accepts the errors of views the measured commit cannot use on that vault, finishes the tour, lists every error under the table, and marks every column whose numbers come from such a run as `PARTIAL`, because memory without a loaded view is not the memory of the full app; such a run proves the identity only through the identity view it does not name. The first open fails when it leaves the vault without an identity. A launch that never reaches usable paint is tried again, at most three times per open, and stays in the result: the failed count stands beside the launch time, each failure is listed, and the script exits with an error code.
- Start every app run under the machine's build lock, so no compile or test runs beside it. The last rows of the table hold the load before the launch and the CPU cores other processes kept busy during it; a run where those are high was disturbed, and its times are not recorded.

## Stability probe and window scenarios

`apps/client/scripts/validation/stability-probe.mjs` stands in for a person who watches for content that pops in. `build --work <folder>` compiles the development binary and both frontends; `run --work <folder>` opens every surface of the desktop and Android shells on a seeded vault, inside the same throwaway folders, buses, and held sync port as an app run. `--surface <id>,<id>` limits it to the surfaces a change touches. Every command holds the build lock. The reference and all later runs use a development-profile binary, because it is the fastest to build and the counts come from the frontend.

- For each surface the probe takes the box of every visible element in the first animation frame that shows it and in the 60 frames after it, and counts the elements that appear late, move or resize, or disappear, and the last frame that changed. Frames are counted by index and never by time, so a slow machine draws later but counts the same. The launch reads what was there before the shell when the probe starts rather than in the next frame, because the main window stays hidden and draws no frame until the shell is mounted. Element counts do depend on when an answer lands between two frames, so a run on a busy machine can report more; a surface above the reference is probed again, up to three launches, and fails only when every one exceeds it.
- `stability-reference.json` beside the script holds the counts of one run at the baseline commit, and for each surface that changed in the second half of its frames or had a problem, the maximum of three runs. `run` exits 2 when a surface exceeds its element counts, or its frame counts by more than two frames. A change may lower a count and never raise one. Only a clean checkout can write the reference, and it compares only with the same vault contents, window size, and clock.
- The reference lists under `unstable` each surface it cannot compare, with the reason. `STREAMING_ALLOWLIST` is where content that streams by design is named with its reason; a seeded vault streams nothing, so it is empty.
- The window's clock starts at a fixed date inside the seeded span. Native code keeps the real clock.
- The Android shell runs in a phone-sized frame of the same WebKit window over the desktop backend, with Android's own commands answered by fixtures. It shows the shell's layout shifts and says nothing about Android's Chromium web view or its speed. Commands the backend refuses there are listed under the results.
- `scenarios --work <folder> --runs 3` times what only a real window can: each main view away and back, ten toggles of Quick notes and Music, typing 200 characters in the 5,000-block page, scrolling the 5,000-task List and toggling tasks. It writes to the launch's throwaway vault copy and compares nothing. Times come from a development binary with software rendering, so they compare only with other scenario runs on the same machine.

## Action contracts

`pnpm -w run action-contracts -- run <tiny | y1 | y4> [label] [action]` performs the registered user actions, or only the named one, on a private copy of a seeded vault, each with the backend calls the frontend makes for it, and writes statements, rows fetched, write transactions, SQLite steps, database bytes read, response bytes and rows, and the median time to `target/action-contracts/`. `pnpm -w run action-contracts -- compare` prints `y1` against `y4` with the ratio per action; given two reports of one profile, it checks that their counts match.

- Growth is judged by SQLite steps, because they cover rows a statement reads and discards and do not measure time. Statements, rows, write transactions, and response sizes must repeat exactly, while a step count that moves by at most 0.01 percent is printed as a note. Rows fetched alone miss a scan that returns one row.
- The seeder plans almost nothing after its last day, so the Android notification reconcile first creates 1,000 future events with a reminder each through the product's save path, on every full profile alike. It runs last, so no other action sees them.
- Database bytes read start from an empty page cache in every call, so they are the page data the call brings into memory or pushes through it, not the size of its rows. A repeated run may differ by a few pages, because rows get random ids. Only Linux reports them.
- Times come from a test build, so they are comparable only between reports of the same machine.
- A cost never fails the run. Plan regressions fail in the hot query registry instead.

## Scale guards

The scale guards in `apps/client/src-tauri/app/src/scale_guards/` are tests that fail when a cost starts to grow with the age of a vault, judged by counts and plans rather than times.

- The plan guard (`crates/ganbaru-db/src/test_support/plan_guard.rs`) reads `EXPLAIN QUERY PLAN` after clearing SQLite statistics and reports every full scan of a table that grows with the vault, so a plan reflects the query and its indexes rather than the row counts of small test data.
- The hot query registry runs the statements of hot backend actions on `tiny` and applies the plan guard to each. Every growing scan must match a registry entry, either accepted with a reason or an expected failure owned by a scale step, and every entry must still match a scan.
- The growth registry lists every device-local table, in the vault or in a device store outside it, with the bound that keeps it from growing with age, and fails on an unlisted, stale, or replicated entry.
- The idle ledger drives each background owner through one simulated hour without input and counts wakes, SQL statements, write transactions, processes, round trips, and events. None of them may grow with the vault: it runs on `tiny` in the normal gate and on `y1` in an ignored test.

## Critical files

- `apps/client/src/lib/benchmark/types.ts`: scenario contract, versions, sampling constants, and state types.
- `apps/client/src/lib/benchmark/dense.ts` and `pomodoro-history.ts`: deterministic dense calendar and Pomodoro history generation.
- `apps/client/src/lib/benchmark/registry.ts`: scenario metadata, suites, and dynamic loaders.
- `apps/client/src/lib/benchmark/runner.ts`: pass orchestration, persisted state, and restart wiring.
- `apps/client/src/lib/benchmark/sampler.ts`: memory sampling and boot timing capture.
- `apps/client/src/lib/benchmark/output.ts`: canonical Markdown formatter.
- `apps/client/src/lib/stores/benchmark-runner.svelte.ts`: UI-facing runner state and suite continuation.
- `apps/client/src/lib/components/diagnostics/BenchmarkOverlay.svelte`: confirmation, running, summary, and error overlays.
- `apps/client/src/lib/components/diagnostics/PerformancePopover.svelte`: benchmark buttons.
- `apps/client/src/lib/calendar/nav-handle.svelte.ts`: headless calendar driver for scenarios.
- `apps/client/src/lib/api/db.ts`: benchmark database selection through `vaultMode`.
- `apps/client/src-tauri/app/src/benchmark.rs` and `benchmark/memory.rs`: benchmark state commands, database prepare and teardown, and memory report. Restart and startup timing stay in `runtime/desktop.rs`.
- `apps/client/src-tauri/app/src/benchmark/seed.rs`: native Pomodoro history seeding, the Chat timeline seed and stream replay commands, and a dense Music library fixture command that no registered scenario uses yet.
- `apps/client/src-tauri/app/src/benchmark/chat_timeline.rs`: deterministic Chat timeline datasets and the paced stream flood replay.

## Constraints

- Benchmarks are not CI. They require a real graphical environment and are affected by WebKit or WebView2 GC heuristics.
- Compare runs on the same host, OS, WebView engine version, window state, and power mode.
- Do not interact with the app during a run.
- Benchmark rows are cross-build comparison signals, not claims about one user's real database.
