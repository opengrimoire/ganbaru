# Performance records

This is the canonical performance record for Ganbaru. Rows are historical measurements, not claims about the current repository head. Do not change recorded rows or benchmark identifiers, so later measurements stay comparable.

The [performance entry point](README.md) and the [benchmark harness](harness.md) own the recording procedure, identifiers, dataset definitions, output shape, and versioning rules.

## Benchmark records

Latest canonical baseline: `2026-06-02-01`.

Canonical rows keep the statistics and memory buckets that support long-run comparisons. Do not keep raw harness diagnostics here, such as per-action counters, fixed guard timings, and redundant averages, unless they answer a specific performance question. Interaction rows use the realistic dense current-window dataset, unless the benchmark asks about empty-state or total-history behavior.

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

Memory uses the best implemented platform metric: PSS on Linux and Working Set on Windows. Do not record macOS memory rows until physical footprint sampling exists. Record the metric in run notes when the platform does not make it obvious.

The harness samples idle memory once per second for 30 seconds after the anchored calendar window is ready. `Min` and `Max` are the lowest and highest values in that window. `End` is the final sample.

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

These rows record memory after real held right-arrow navigation in week view, with a practical full visible window. The harness holds right arrow for the fixed duration and releases it. It then samples memory once per second for 30 seconds. `Min` and `Max` are the lowest and highest values in that window. `End` is the final sample.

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

Rows report the user-visible time to open a panel for the two calendar panel actions, with a practical full visible window. The harness doc owns the fixed repetition count.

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

Rows report one 1000-event add or update pass against the practical dense dataset. Smaller repeated import runs are diagnostic variance checks and stay out of the long-run record.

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

## Performance plan, baseline and final

Run `2026-12-14-01` is the baseline at build ref be90b6ad5 and runs `2026-12-16-01` to `2026-12-16-03` are the final ones at build refs 06688154b and 6b5671cda, which differ only in a Chat frontend effect and app run test code. All are software-rendered release app runs on the headless build machine (the [release app run](harness.md#release-app-runs-on-a-headless-machine) method, Broadway display, no GPU), so absolute times are slower than a desktop with a GPU; compare them only with each other. The seeded vaults `y1` and `y4` are one and four years of data. Memory is Pss summed over all app processes, in MB.

| Run | Ref | Measure | Result |
|---|---|---|---|
| 2026-12-14-01 | be90b6ad5 | Launch to usable paint, `y4`, median ms | 170,381 |
| 2026-12-14-01 | be90b6ad5 | Usable paint, `y4` over empty vault | 85.5 |
| 2026-12-14-01 | be90b6ad5 | Pss after launch | 476 |
| 2026-12-14-01 | be90b6ad5 | Pss growth after the tour and 30 idle minutes | 1,365 |
| 2026-12-14-01 | be90b6ad5 | Calendar memory kept after 60 week steps | 18.8 |
| 2026-12-14-01 | be90b6ad5 | Pss added per repeated round, after round 2 | 176 (75 to 277) |
| 2026-12-16-01 | 06688154b | Launch to usable paint, `y4`, median ms | 9,069 (4,388 to 13,749) |
| 2026-12-16-01 | 06688154b | Launch to usable paint, empty vault, median ms | 1,904 |
| 2026-12-16-01 | 06688154b | Usable paint, `y4` over empty vault | 4.76 |
| 2026-12-16-02 | 6b5671cda | Pss after launch, `y1` | 465.9 |
| 2026-12-16-02 | 6b5671cda | Pss growth after the tour and 30 idle minutes, `y1` | 635.8 |
| 2026-12-16-02 | 6b5671cda | Calendar memory kept after 60 week steps, `y1` | 5.8 |
| 2026-12-16-02 | 6b5671cda | Pss added per repeated round, after round 2, `y1` | 46.3 (44.6 to 47.9): web 43.7, main 2.5 |
| 2026-12-16-03 | 6b5671cda | Pss added per repeated round, after round 2, `y1`, with `--log-gc` | 53.0 (47.3 to 58.6): web 39.8, main 13.1 |
| 2026-12-16-03 | 6b5671cda | Live JS heap after a full collection, rounds 1 to 5 | 72.6, 60.4, 74.6, 68.7, 60.5 |

The JS heap no longer grows from round to round, so the remaining web process growth of about 40 MB a round is WebKitGTK memory outside the JS heap; the Rust process adds 2.5 to 13 MB a round and varies between runs.

### Cost of four years of data over one

Action contracts on the seeded vaults at build ref 06688154b: each cell is `y1` / `y4`, and the ratios are `y4` over `y1`. Window-bounded actions should keep a ratio near 1; whole-vault reads (marked "whole") grow with the data by design.

| Action | Statements | Rows fetched | Write transactions | VM steps | Database bytes read | Response bytes | Response rows | Median ms | Step ratio | Bytes read ratio | Time ratio |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| calendar-week-render | 11 / 11 | 887 / 1898 | 0 / 0 | 158193 / 290314 | 1613824 / 5246976 | 342763 / 517020 | 155 / 155 | 70.23 / 150.83 | 1.84 | 3.25 | 2.15 |
| calendar-week-focus | 7 / 7 | 100 / 106 | 0 / 0 | 63682 / 69850 | 794624 / 2039808 | 80471 / 80336 | 79 / 79 | 30.00 / 32.00 | 1.10 | 2.57 | 1.07 |
| calendar-day-music | 9 / 9 | 354 / 1386 | 0 / 0 | 49111 / 180055 | 606208 / 1822720 | 0 / 0 | 8 / 8 | 19.11 / 62.86 | 3.67 | 3.01 | 3.29 |
| calendar-week-notifications | 7 / 7 | 143 / 521 | 0 / 0 | 27759 / 79791 | 684032 / 1740800 | 29132 / 93447 | 15 / 24 | 19.24 / 43.62 | 2.87 | 2.54 | 2.27 |
| focus-snapshot-no-run | 1 / 1 | 1 / 1 | 0 / 0 | 15 / 15 | 8192 / 8192 | 389 / 389 | 1 / 1 | 0.30 / 0.35 | 1.00 | 1.00 | 1.16 |
| projects-workspace-load (whole) | 7 / 7 | 90 / 270 | 0 / 0 | 2332 / 7192 | 102400 / 163840 | 31439 / 95653 | 90 / 270 | 3.64 / 7.77 | 3.08 | 1.60 | 2.14 |
| project-list-page-1 | 17 / 17 | 165 / 182 | 0 / 0 | 3580592 / 3582559 | 19464995 / 31129781 | 78530 / 82772 | 100 / 100 | 158.71 / 157.89 | 1.00 | 1.60 | 0.99 |
| project-list-page-5 | 18 / 18 | 173 / 189 | 0 / 0 | 3573870 / 3575738 | 19546915 / 31178933 | 79856 / 83931 | 100 / 100 | 140.69 / 157.62 | 1.00 | 1.60 | 1.12 |
| project-kanban-load | 27 / 27 | 485 / 515 | 0 / 0 | 1234661 / 1252511 | 6316032 / 6823936 | 230645 / 238200 | 300 / 300 | 97.33 / 99.79 | 1.01 | 1.08 | 1.03 |
| project-gantt-load | 15 / 15 | 3304 / 3417 | 0 / 0 | 866944 / 902986 | 6508544 / 9134080 | 1592316 / 1650373 | 1999 / 2070 | 178.85 / 186.72 | 1.04 | 1.40 | 1.04 |
| task-detail-open | 13 / 13 | 7 / 7 | 0 / 0 | 415 / 415 | 151552 / 163840 | 2845 / 2889 | 1 / 1 | 2.18 / 1.89 | 1.00 | 1.08 | 0.86 |
| notes-workspace-shell (whole) | 9 / 9 | 1515 / 5881 | 0 / 0 | 700678 / 1041562 | 1794048 / 5750784 | 476640 / 1845931 | 1513 / 5879 | 64.85 / 166.52 | 1.49 | 3.21 | 2.57 |
| notes-page-open-5000-blocks | 6 / 6 | 5083 / 5083 | 0 / 0 | 590052 / 590095 | 9871360 / 10006528 | 1440437 / 1442257 | 5000 / 5000 | 154.20 / 169.82 | 1.00 | 1.01 | 1.10 |
| chat-channel-list (whole) | 5 / 5 | 8 / 8 | 0 / 0 | 25047 / 24410 | 1499136 / 1961984 | 2090 / 2112 | 2 / 2 | 3.92 / 6.25 | 0.97 | 1.31 | 1.59 |
| chat-channel-page-50 | 14 / 14 | 148 / 143 | 0 / 0 | 34865 / 34716 | 3084288 / 4173824 | 51475 / 50810 | 50 / 50 | 398.27 / 416.29 | 1.00 | 1.35 | 1.05 |
| chat-reply-thread | 26 / 26 | 21 / 36 | 1 / 1 | 2133 / 3687 | 348160 / 610304 | 4083 / 8522 | 2 / 6 | 30.16 / 73.77 | 1.73 | 1.75 | 2.45 |
| agent-timeline-page | 4 / 4 | 113 / 113 | 0 / 0 | 6964 / 6964 | 143360 / 167936 | 50582 / 50582 | 100 / 100 | 7.31 / 7.49 | 1.00 | 1.17 | 1.02 |
| personal-notices (whole) | 3 / 3 | 1 / 1 | 0 / 0 | 11344 / 11281 | 1556480 / 2539520 | 2 / 2 | 0 / 0 | 2.60 / 4.85 | 0.99 | 1.63 | 1.87 |
| quick-notes-page-1 | 6 / 6 | 194 / 198 | 0 / 0 | 5602 / 5642 | 663552 / 868352 | 60462 / 62929 | 60 / 60 | 6.38 / 7.05 | 1.01 | 1.31 | 1.11 |
| quick-notes-page-10 | 6 / 6 | 194 / 191 | 0 / 0 | 5879 / 5849 | 311296 / 475136 | 61539 / 62302 | 60 / 60 | 6.37 / 7.36 | 0.99 | 1.53 | 1.16 |
| search-tab-open (whole) | 3 / 3 | 1257 / 5007 | 0 / 0 | 103525 / 332089 | 1748992 / 2846720 | 4 / 4 | 1257 / 5007 | 16.44 / 69.41 | 3.21 | 1.63 | 4.22 |
| desktop-boot (whole) | 78 / 78 | 2256 / 7953 | 2 / 2 | 1882644 / 5351694 | 60411904 / 386314240 | 688537 / 2356619 | 40 / 40 | 683.37 / 1147.91 | 2.84 | 6.39 | 1.68 |
| task-done-toggle | 35 / 35 | 180 / 197 | 1 / 1 | 3761300 / 3857879 | 30458659 / 49381557 | 80347 / 84609 | 100 / 100 | 179.64 / 248.16 | 1.03 | 1.62 | 1.38 |
| task-move | 28 / 28 | 204 / 221 | 1 / 1 | 3606114 / 3661624 | 20726563 / 34980021 | 79659 / 83896 | 100 / 100 | 168.44 / 225.93 | 1.02 | 1.69 | 1.34 |
| task-done-toggle-16000-completed | 35 / 35 | 189 / 179 | 1 / 1 | 11736579 / 11826154 | 271468720 / 287263726 | 86064 / 83538 | 100 / 100 | 604.30 / 644.31 | 1.01 | 1.06 | 1.07 |
| notes-block-save | 18 / 18 | 12 / 12 | 1 / 1 | 2797 / 2797 | 200704 / 208896 | 892 / 892 | 1 / 1 | 18.89 / 18.67 | 1.00 | 1.04 | 0.99 |
| notes-search-after-edit | 22 / 22 | 9 / 9 | 1 / 1 | 2035 / 2561 | 425984 / 712704 | 828 / 828 | 1 / 1 | 9.03 / 10.48 | 1.26 | 1.67 | 1.16 |
| sync-status (whole) | 12 / 12 | 8 / 8 | 0 / 0 | 159 / 159 | 31301632 / 83292160 | 0 / 0 | 0 / 0 | 17.97 / 37.37 | 1.00 | 2.66 | 2.08 |
| calendar-occurrence-edit | 171 / 171 | 430 / 1462 | 1 / 1 | 55776 / 193920 | 1249280 / 3235840 | 68286 / 254477 | 15 / 15 | 72.31 / 177.99 | 3.48 | 2.59 | 2.46 |
| sync-launch-pass (whole) | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 8.22 / 8.38 | 1.00 | 1.00 | 1.02 |
| sync-idle-pass (whole) | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0.28 / 0.32 | 1.00 | 1.00 | 1.15 |
| chat-message-post | 46 / 46 | 170 / 162 | 2 / 2 | 87319 / 85609 | 6283264 / 8261632 | 53611 / 52364 | 1 / 1 | 430.53 / 418.85 | 0.98 | 1.31 | 0.97 |
| quick-note-save | 11 / 11 | 2 / 2 | 1 / 1 | 1406 / 1406 | 184320 / 200704 | 565 / 565 | 1 / 1 | 7.09 / 6.99 | 1.00 | 1.09 | 0.98 |
| project-checkpoint | 2312 / 2310 | 1436 / 1438 | 1 / 1 | 237547 / 237336 | 20853080 / 28656256 | 89 / 89 | 1 / 1 | 1224.55 / 1106.52 | 1.00 | 1.37 | 0.90 |
| vault-open (whole) | 39 / 39 | 19 / 19 | 0 / 0 | 831 / 831 | 122880 / 135168 | 0 / 0 | 0 / 0 | 229.97 / 236.01 | 1.00 | 1.10 | 1.03 |
| android-notification-reconcile | 7 / 7 | 2125 / 2493 | 0 / 0 | 771180 / 819660 | 1200128 / 2129920 | 243747 / 242799 | 255 / 254 | 217.14 / 225.43 | 1.06 | 1.77 | 1.04 |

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

### Server with a full copy that also delivers

Recorded 2026-12-23 at build ref 9baa58470 on the same mini PC, with no other build running. "Before" is build ref 6858b597d, without delivery, or 33f09ac54 for the shared space passes. The server rows use the static x86_64 release build and run as real processes on loopback. The app rows use the commands in `docs/testing/README.md`.

| Measure | Budget | Result | Status |
|---|---|---|---|
| Resident memory of the full copy, delivery off | At most 1 MiB over before | 9.3 against 8.6 MiB without a vault, 37.7 against 36.8 MiB with a small vault, 38.8 against 38.0 MiB after exchanges | Met |
| Resident memory of the delivery process, idle | At most 24 MiB | 8.5 MiB | Met |
| Resident memory of the delivery process with 10 connections | At most 64 MiB | 11.2 MiB with 2,100 records and 10 waiting connections, 11.3 MiB after load | Met |
| Sync with the full copy while the delivery process takes load | At most 10% slower at the median | Nothing to move: 25.7 ms at rest, 27.0 ms beside 66 stored records a second, 26.2 ms beside 129. 50 changed projects: 77.9 ms, 79.0 ms, and 82.2 ms | Met, 5.5% slower at most |
| Service pass over spaces shared through the full copy | Time within 5% of a separate encrypted server, with no more connections | 1 space: 36.7 ms idle and 97.2 ms active, 1 connection. 10 spaces: 215 ms and 759 ms, 10 connections. A separate encrypted server before: 39.9, 99.9, 226, and 783 ms, with 2 and 11 connections | Met |
| Idle hour and action costs of a vault that never shares | Same counts as before | All rows of the idle ledger and all 36 actions of the tiny vault are the same | Met |

The full copy used 0.7 to 0.9 MiB more. All of it is program code that the kernel maps from the file and can drop again. Private memory did not change. The dynamically linked test build of the same source grew by 0.7 to 1.4 MiB for the same reason. That build is not shipped.

The pass beside a full copy opens one connection less, because the vault itself stays with the full copy. In the load rows, 10 connections send records: ten a second each, or without a pause.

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

The service pass runs a coordinator and an enrolled computer in one process over an in-memory dialer. The in-process transfer moves every request and chunk through the control frame encoding and validation, without TLS or a socket. An idle pass exchanged no shared space, and the cost grows linearly with idle spaces. Most of it is user CPU with few file syncs.

At c05f45dab, before the selection cache, the 50-space idle pass took 2,398 ms on the coordinator and 1,956 ms on the enrolled computer, about 37 to 50 ms per idle space. About two thirds of that was the authorization selection: every idle space resolved its chain about 30 times per pass, and decoded the same stored records each time. The engine now keeps the last selection of each space against the exact stored charter and verified record bytes it read, so any change to those rows recomputes it.

The remaining per-space cost is mostly opening the space key epochs (about 10 ms, mostly cryptography) and the per-space people maintenance (about 8 ms). Follow-up: reuse the opened epoch keys while the key envelopes are unchanged, and skip people maintenance for a space whose membership did not change.

The resolver and write rules are on in the shared rows: tasks resolve into the project's space as they seal, and each applied operation is checked against its author's capabilities. The personal controls are measured at this ref, not at the merge base. The apply control matches the recorded Projects apply row below.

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

The benchmark harness does not produce package size, but it is deterministic enough to track here. Use decimal MB from the byte size.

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
