# Performance records

This is the canonical performance record for Ganbaru. Rows are historical measurements, not claims about the current repository head. Preserve recorded rows and benchmark identifiers so later measurements remain comparable.

Recording procedure, identifiers, dataset definitions, output shape, and versioning rules live in the [performance entry point](README.md) and [benchmark harness](harness.md).

## Benchmark records

Latest canonical baseline: `2026-06-02-01`.

Canonical rows keep the statistics and memory buckets that can support long-run comparisons. Raw harness diagnostics such as per-action counters, fixed guard timings, and redundant averages are not preserved here unless they answer a specific performance question. Interaction rows use the realistic dense current-window dataset unless the benchmark is explicitly asking about empty-state or total-history behavior.

### Run metadata

| Run | Harness | Anchor date | Build ref | Platform | Notes |
|---|---|---|---|---|---|
| 2026-05-12-01 | v1 | 2026-05-12 | 0.1.0+b75c37a | Linux Ubuntu 24.04.4 LTS |  |
| 2026-05-16-01 | v1 | 2026-05-16 | 0.1.0+043fa1c-dirty | Linux Ubuntu 24.04.4 LTS |  |
| 2026-05-21-01 | v1 | 2026-05-21 | 0.1.0+89e2765 | Linux Ubuntu 24.04.4 LTS |  |
| 2026-06-02-01 | v1 | 2026-06-02 | 0.1.0+d946cea | Linux Ubuntu 24.04.4 LTS |  |

### Startup boot

Use `Launch median ms` as the headline app-open comparison value. `Usable paint median ms` marks when the app is ready for interaction.

| Run | Dataset | Runs | Usable paint median ms | Launch median ms | Launch P95 ms |
|---|---|---:|---:|---:|---:|
| 2026-05-12-01 | base-0 | 5 | 293 | 887 | 931 |
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | 5 | 667 | 1253 | 1664 |
| 2026-05-12-01 | dense-v1-r10y-s1-d1 | 5 | 797 | 1337 | 1753 |
| 2026-05-16-01 | base-0 | 5 | 319 | 912 | 1417 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | 5 | 887 | 1502 | 1915 |
| 2026-05-16-01 | dense-v1-r10y-s1-d1 | 5 | 1237 | 1877 | 2237 |
| 2026-05-21-01 | base-0 | 5 | 344 | 932 | 1309 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | 5 | 884 | 1442 | 1812 |
| 2026-05-21-01 | dense-v1-r10y-s1-d1 | 5 | 1047 | 2073 | 2087 |
| 2026-06-02-01 | base-0 | 5 | 363 | 956 | 1040 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | 5 | 995 | 1568 | 1700 |
| 2026-06-02-01 | dense-v1-r10y-s1-d1 | 5 | 1845 | 2444 | 2544 |

### Idle memory

Memory uses the best implemented platform metric: PSS on Linux and Working Set on Windows. macOS memory rows must not be recorded until physical footprint sampling is implemented. Record the metric in run notes whenever it is not obvious from the platform. The harness samples idle memory once per second for 30 seconds after the anchored calendar window is ready. `Min` and `Max` are the lowest and highest values observed during that window. `End` is the final sample.

| Run | Dataset | Statistic | Backend MB | Frontend MB | Network MB | Total MB |
|---|---|---|---:|---:|---:|---:|
| 2026-05-12-01 | base-0 | Min | 111.9 | 193.6 | 19.3 | 325 |
| 2026-05-12-01 | base-0 | Max | 112.5 | 196.0 | 19.4 | 328 |
| 2026-05-12-01 | base-0 | End | 111.9 | 194.6 | 19.4 | 326 |
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | Min | 115.3 | 242.7 | 19.0 | 378 |
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | Max | 115.9 | 254.9 | 19.1 | 390 |
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | End | 115.3 | 247.5 | 19.1 | 382 |
| 2026-05-12-01 | dense-v1-r10y-s1-d1 | Min | 114.7 | 247.8 | 19.3 | 382 |
| 2026-05-12-01 | dense-v1-r10y-s1-d1 | Max | 115.3 | 262.0 | 19.4 | 397 |
| 2026-05-12-01 | dense-v1-r10y-s1-d1 | End | 114.7 | 250.4 | 19.4 | 384 |
| 2026-05-16-01 | base-0 | Min | 118.3 | 201.1 | 20.9 | 340 |
| 2026-05-16-01 | base-0 | Max | 118.9 | 205.8 | 21.0 | 345 |
| 2026-05-16-01 | base-0 | End | 118.3 | 202.0 | 21.0 | 341 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | Min | 121.8 | 270.0 | 21.2 | 414 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | Max | 122.6 | 287.7 | 21.3 | 431 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | End | 121.8 | 287.4 | 21.3 | 430 |
| 2026-05-16-01 | dense-v1-r10y-s1-d1 | Min | 122.1 | 275.6 | 20.9 | 419 |
| 2026-05-16-01 | dense-v1-r10y-s1-d1 | Max | 122.6 | 288.3 | 21.0 | 431 |
| 2026-05-16-01 | dense-v1-r10y-s1-d1 | End | 122.1 | 284.9 | 21.0 | 428 |
| 2026-05-21-01 | base-0 | Min | 106.6 | 190.8 | 17.3 | 315 |
| 2026-05-21-01 | base-0 | Max | 107.2 | 193.4 | 17.4 | 318 |
| 2026-05-21-01 | base-0 | End | 106.6 | 191.6 | 17.4 | 316 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | Min | 110.0 | 260.3 | 17.3 | 388 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | Max | 110.1 | 269.5 | 17.4 | 397 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | End | 110.1 | 262.6 | 17.4 | 390 |
| 2026-05-21-01 | dense-v1-r10y-s1-d1 | Min | 111.2 | 260.6 | 17.4 | 389 |
| 2026-05-21-01 | dense-v1-r10y-s1-d1 | Max | 111.3 | 273.4 | 17.5 | 402 |
| 2026-05-21-01 | dense-v1-r10y-s1-d1 | End | 111.3 | 262.3 | 17.5 | 391 |
| 2026-06-02-01 | base-0 | Min | 118.5 | 205.1 | 20.1 | 344 |
| 2026-06-02-01 | base-0 | Max | 119.3 | 209.2 | 20.2 | 348 |
| 2026-06-02-01 | base-0 | End | 118.8 | 209.2 | 20.2 | 348 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | Min | 130.4 | 277.0 | 20.1 | 427 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | Max | 130.4 | 287.0 | 20.2 | 438 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | End | 130.4 | 278.9 | 20.2 | 429 |
| 2026-06-02-01 | dense-v1-r10y-s1-d1 | Min | 129.7 | 281.1 | 20.1 | 432 |
| 2026-06-02-01 | dense-v1-r10y-s1-d1 | Max | 130.4 | 290.1 | 20.2 | 440 |
| 2026-06-02-01 | dense-v1-r10y-s1-d1 | End | 129.7 | 288.2 | 20.2 | 438 |

### Calendar held navigation memory

This records post-action memory after reproducing real held right-arrow navigation in week view against a practical full visible window. The harness holds right arrow for the fixed duration, releases it, then samples memory once per second for 30 seconds. `Min` and `Max` are the lowest and highest values observed during that window. `End` is the final sample.

| Run | Dataset | Statistic | Backend MB | Frontend MB | Network MB | Total MB |
|---|---|---|---:|---:|---:|---:|
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | Min | 116.0 | 269.5 | 19.3 | 405 |
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | Max | 116.7 | 313.8 | 19.3 | 450 |
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | End | 116.0 | 273.2 | 19.3 | 408 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | Min | 120.8 | 312.7 | 20.9 | 455 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | Max | 121.5 | 373.5 | 21.0 | 516 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | End | 120.8 | 315.1 | 21.0 | 457 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | Min | 110.8 | 362.7 | 17.4 | 491 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | Max | 111.4 | 371.1 | 17.4 | 500 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | End | 110.8 | 363.2 | 17.4 | 491 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | Min | 145.0 | 354.2 | 20.2 | 519 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | Max | 146.3 | 398.1 | 20.3 | 565 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | End | 145.0 | 355.9 | 20.3 | 521 |

### Calendar panel latency

Rows report user-visible panel-open elapsed time for the two calendar panel actions with a practical full visible window. The fixed repetition count is defined by the harness spec and is not repeated in this canonical table.

| Run | Dataset | Action | Median ms | P95 ms |
|---|---|---|---:|---:|
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | click existing event | 88 | 101 |
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | click empty time slot | 100 | 105 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | click existing event | 156 | 191 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | click empty time slot | 159 | 175 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | click existing event | 121 | 133 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | click empty time slot | 138 | 155 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | click existing event | 127 | 147 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | click empty time slot | 148 | 168 |

### Calendar import operations

Rows report one 1000-event add or update pass against the practical dense dataset. Smaller repeated import rows are diagnostic variance checks and are not part of the long-run record.

| Run | Dataset | Metric | Value ms |
|---|---|---|---:|
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | bulk import 1000 add | 305 |
| 2026-05-12-01 | dense-v1-r1y-s1-d1 | bulk import 1000 update | 330 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | bulk import 1000 add | 592 |
| 2026-05-16-01 | dense-v1-r1y-s1-d1 | bulk import 1000 update | 584 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | bulk import 1000 add | 459 |
| 2026-05-21-01 | dense-v1-r1y-s1-d1 | bulk import 1000 update | 474 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | bulk import 1000 add | 848 |
| 2026-06-02-01 | dense-v1-r1y-s1-d1 | bulk import 1000 update | 902 |

## Memory kept per app run round

Recorded 2026-12-15 at build ref ff66ca216 with `app-run.mjs` on the `y1` seeded vault, five rounds, no Calendar week steps, one repeat each; the headless machine, method, and Pss sampling are those of the [release app runs](harness.md#release-app-runs-on-a-headless-machine). A round is the tour; the content round adds 15 projects, 20 Notes pages, and 15 Chat channels, the same rows every round. Memory is the mean Pss each round added from round 3 on, with the lowest and highest round in parentheses. The JS heap is the web process heap after a full collection, read from `--log-gc`.

| Round | Web MB | Main MB | Network MB | All MB | JS heap MB |
|---|---:|---:|---:|---:|---:|
| Tour only | 3.7 (3.0 to 4.3) | 0.0 | 0.0 | 3.7 | 0 |
| Tour and content | 163.6 (153.6 to 173.6) | 7.1 (0.3 to 13.9) | -0.4 | 170.3 (153.9 to 186.6) | 100 |

The JS heap grows only while Notes pages open, by 4.5 to 5 MB for each page opened, although every round opens the same 20 pages; projects and Chat channels keep nothing after the first round, and the rest of the web process growth follows the JS heap.

## Sync server

Recorded 2026-10-30 at build ref b4c237a4 with a release build of `ganbaru-sync-relay` as its own process on loopback, on a headless Linux x86_64 mini PC with 8 cores and 7 GB of memory. No other build ran. Client CPU excludes the relay process. The record share is standalone open and seal time over the same records, divided by push and pull CPU. Memory is sampled from `/proc`; 1 MiB is 1,024 KiB.

| Measure | Budget | Result | Status |
|---|---|---|---|
| Record encryption and decryption | Under 5% of client pass CPU | 8.0% of push and pull CPU for 2,000 small records (mean 879 bytes), 3.7% once applying them counts; 1.2% of push and pull CPU for 100 records of about 60 KB | Missed for small records without apply |
| Backup creation | Within 15% of the plaintext archive time | 4,930 ms against 4,168 ms, 18.3% slower (median of 5 rounds, 100,000 notes and 96 MiB of incompressible data, 106 MB archive); the file grows by 0.004% | Missed |
| Relay memory | Under 64 MiB resident with 10 connected devices | 16.9 MiB resident, 14.9 MiB proportional, 17.5 MiB peak, after storing about 2,100 records with 10 connections held in wait | Met |
| Relay storage overhead | Under 64 bytes per record beyond ciphertext | 299 bytes per record: the format's 73 bytes of clear header and nonce, and 226 bytes of SQLite growth per row | Missed |
| Anchor idle memory | Under 150 MiB resident | 32.1 MiB resident, 30.2 MiB proportional, stable for 3 minutes, on a tiny vault | Met for a tiny vault; a full vault is pending |

The 10 connections rotate across three device identities, because the relay tracks connections and not devices. The format alone exceeds the storage budget, so meeting it needs a format change or a revised budget; the missed budgets are recorded here, not resolved.

Pending physical acceptance, not estimated:

- A pass with nothing to send under 1 second over broadband.
- 1,000 operations from a phone to a desktop through a rented server in under 15 seconds on a 10 Mbit/s uplink.
- An arm64 home server applying a 100,000-operation catch-up in under 5 minutes, and its idle memory with a full vault.
- Android battery use.

## Sync with many shared spaces

Recorded 2026-11-29 at build ref b7e5598b6 (clean source tree) with release test builds, on the headless Linux x86_64 mini PC with 8 cores and 7 GB of memory. The build and test locks were held for the whole run, so no other build or test ran; the load average stayed between 1.0 and 1.6. The replica rows ran with debug assertions on for `ganbaru-collaboration` alone, which its test feature requires. Each time is the median of 5 runs, or of 11 passes for the service pass. No collaboration measurement existed before this step, so every row is the baseline. Commands are in `docs/testing/README.md`.

| Measure | Budget | Result | Status |
|---|---|---|---|
| Service pass with 1 idle shared space | None set | Coordinator 47 ms, enrolled computer 75 ms (its pass includes the coordinator answering it in process) | Baseline |
| Service pass with 10 idle shared spaces | None set | Coordinator 248 ms, enrolled computer 284 ms | Baseline |
| Service pass with 50 idle shared spaces | Not 50 times the 1-space pass | Coordinator 930 ms (19.9 times), enrolled computer 1,050 ms (14.0 times); about 18 to 20 ms per idle space, CPU-bound | Met by the ratio |
| Service pass with 5 shared spaces, all active | None set | Coordinator 227 ms applying, enrolled computer 554 ms sealing and exchanging one new task in each space | Baseline |
| Service pass with 5 active of 50 shared spaces | None set | Coordinator 1,033 ms, enrolled computer 1,908 ms | Baseline |
| Service memory added by shared spaces | None set | 0.7, 1.0, and 2.0 MiB resident for 1, 10, and 50 idle spaces, 1.0 MiB with 5 of 5 active and 1.9 MiB with 5 active of 50, over about 77 MiB for both replicas in one test process | Baseline |
| Shared-space seal of 100 changed tasks | 20 ms (the personal seal budget) | Founder 128 ms (108 to 131), guest editor 127 ms (96 to 152), personal control 102 ms (98 to 102) | Missed, as the personal control at this ref is; the control runs the collaboration seal path, so it does not show that a 102 ms personal seal predates collaboration |
| Shared-space apply of 16 single-task operations | 50 ms | Guest editor from the founder 44 ms (23 to 56), founder from the guest editor 57 ms (24 to 70), personal control 45 ms (25 to 45) | At the budget, noisy: over five rounds the founder median was 45 to 58 ms, both with and without the selection cache |
| Checkpoint of a small project (10 tasks, 5 operations, 11.6 KB) | None set | Build 2.2 ms, in-process transfer 0.12 ms in 1 chunk, import 51 ms | Baseline |
| Checkpoint of a typical project (200 tasks, 17 operations, 136 KB) | None set | Build 2.3 ms, in-process transfer 1.4 ms in 1 chunk, import 436 ms | Baseline |
| Checkpoint of a large project (2,000 tasks, 130 operations, 1.31 MB) | None set | Build 23 ms, in-process transfer 15 ms in 3 chunks, import 3,808 ms | Baseline |

The service pass runs a coordinator and a enrolled computer in one process over an in-memory dialer; an idle pass exchanged no shared space, and the cost grows linearly with idle spaces. Most of it is user CPU with few file syncs. At c05f45dab, before the selection cache, the 50-space idle pass took 2,398 ms on the coordinator and 1,956 ms on the enrolled computer, about 37 to 50 ms per idle space. About two thirds of that was the authorization selection: every idle space resolved its chain about 30 times per pass, each time decoding the same stored records again. The engine now keeps the last selection of each space against the exact stored charter and verified record bytes it read, so any change to those rows recomputes it. The remaining per-space cost is mostly opening the space key epochs (about 10 ms, mostly cryptography) and the per-space people maintenance (about 8 ms). Follow-up: reuse the opened epoch keys while the key envelopes are unchanged, and skip people maintenance for a space whose membership did not change. The in-process transfer moves every request and chunk through the control frame encoding and validation, without TLS or a socket. The resolver and write rules are on in the shared rows: tasks resolve into the project's space as they seal, and each applied operation is checked against its author's capabilities. The personal controls are measured at this ref, not at the merge base; the apply control matches the recorded Projects apply row below.

The engine budgets measured in the same run, at the same ref:

| Measure | Budget | Result | Status |
|---|---|---|---|
| Capture overhead per write | 200 µs | 87 µs | Met |
| Seal of 100 changed Quick notes | 20 ms | 69 ms (65 to 69) | Missed before collaboration: 66 to 68 ms at the merge base |
| Apply of a 16-operation batch | 50 ms | 18 ms | Met |
| Apply of a 16-operation Projects batch | 50 ms | 42 ms | Met |
| Apply of one 16-change operation | 50 ms | 15 ms | Met |
| Seal of a closed Focus run with 40 segments and 300 block events | 100 ms | 209 ms | Missed before collaboration: 189 to 212 ms at the merge base |
| Apply retaining displaced versions against the anchor | 1.1 times | 1.07 times (0.83 to 1.29 over 11 pairs) | Met in this round, noisy: 0.93 to 1.09 times at the merge base, 1.02 to 1.19 times at c05f45dab |
| Removal excluding 1,024 applied operations | 1 s | 313 ms | Met |
| Fork exclusion of 1,024 applied operations, member and anchor | 1 s | 305 ms and 233 ms | Met |
| Apply of a 64-operation continuing group | 50 ms, recorded | 74 ms | Recorded |
| Seal and apply of 1,000 imported Calendar events | 3 s and 10 s, recorded | 1.9 s and 1.7 s | Recorded |
| Apply of a 1,000-block Notes page, and save of a 2,048-character block | 2 s and 50 ms, recorded | 1.36 s and 11 ms | Recorded |

The three missed budgets were rerun at c05f45dab against the merge base of the collaboration branch with `dev` (175851d67), alternating two rounds of each ref under the same locks, with the load average between 1.0 and 1.3. Both seal misses predate collaboration: Quick notes took 66 to 68 ms at the merge base and 68 to 70 ms at c05f45dab, and the Focus seal took 189 to 212 ms there and 210 to 260 ms at c05f45dab, so a Focus regression of up to about 20% is not ruled out. The retention ratio spreads from 0.7 to 1.6 within one run at both refs; it passed both merge base rounds (1.09 and 0.93) and one of the two rounds at c05f45dab (1.19 and 1.02), so the ratio alone shows no clear regression. The absolute apply of 256 superseding updates did rise, from 270 to 336 ms at the merge base to 378 to 428 ms at c05f45dab, on member and anchor alike, and was 344 to 361 ms at b7e5598b6; it is accepted because it has no budget of its own, both sides of the ratio rose together, and the budgeted personal 16-operation applies still meet 50 ms. Its cause is not attributed.

Pending, run in the app (not measured here, because they need the running app and a display):

- App start with 50 shared roots: cold start to an interactive sidebar, against the same vault without shares.
- Sidebar load with 50 shared roots: time to list and badge every shared root, and memory after it settles.

## Package size

Package size is not produced by the benchmark harness, but it is deterministic enough to track here. Use decimal MB from byte size.

```bash
stat -c "%n %s" target/release/bundle/deb/*.deb target/release/bundle/rpm/*.rpm target/release/bundle/appimage/*.AppImage
```

| Date | Phase | What changed | Artifact | MB | Build host |
|---|---|---|---|---:|---|
| 2026-04-02 | Phase 1 | Baseline: calendar, pomodoro, kanban, performance panel | .deb | 7.0 | Linux |
| 2026-05-03 | Phase 1 | Event panel polish and startup memory work | .deb | 7.4 | Linux |
| 2026-05-03 | Phase 1 | Event panel polish and startup memory work | .rpm | 7.4 | Linux |
| 2026-05-03 | Phase 1 | Event panel polish and startup memory work | .AppImage | 80.9 | Linux |
| 2026-05-12 | Phase 1 | Harness v1 benchmark baseline | .deb | 8.1 | Linux |
| 2026-05-12 | Phase 1 | Harness v1 benchmark baseline | .rpm | 8.1 | Linux |
| 2026-05-12 | Phase 1 | Harness v1 benchmark baseline | .AppImage | 83.2 | Linux |
| 2026-06-02 | Phase 1 | Harness v1 benchmark run | .deb | 20.8 | Linux |
| 2026-06-02 | Phase 1 | Harness v1 benchmark run | .rpm | 20.8 | Linux |
| 2026-06-02 | Phase 1 | Harness v1 benchmark run | .AppImage | 95.4 | Linux |
