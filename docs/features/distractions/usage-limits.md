# Distraction usage limits

Usage limits are independent daily or weekly budgets. They apply whenever a local adapter can observe a configured website or application, not only during Pomodoro.

## Limit model

A limit has a stable identity, an optional display name, an enabled state, at least one daily or weekly budget, and at least one linked entry or category. Entries can represent the same habit across platforms, such as a website host, an Android package, and a desktop application. Overlapping sources count once per limit.

- A single-entry limit can take its name from the entry. A multi-entry limit needs a group name.
- New limits default to one hour daily and no weekly budget.
- Each linked source uses an event-palette color, always paired with a label.
- The usage bar of a category shows one part for each service that used it. A service joins its website, its phone app, and its computer app under one color when their names match. A service of a built-in category shows its usual name, such as YouTube, whether the site or an app was used.
- The details of a bar list each part with its time and with the place it was used from: a website, a phone app, or a computer app. They open when the pointer rests on the bar, or on a press on a touch screen.
- Totals keep the twelve longest used sources of each category and entry. The category shows the rest under its own name.
- A category counts its websites, phone apps, and computer apps together. It can be built-in or custom.
- A category limit counts the category even when the category is not blocked during Focus, because the two choices are independent. It leaves out the website and app exceptions.
- A gaming limit counts the games and not their launcher, such as Steam or Epic Games, because a launcher stays open to download and update games. A user who wants to limit a launcher adds it to the limit as an app or to a custom category. Blocking the gaming category still closes the launchers.
- A limit that names one category and nothing else takes the name of that category. The welcome tour gives every category one limit of its own, switched on with 90 minutes a day and seven hours a week. A vault gets these limits once, so a limit that the user changed or switched off stays that way.
- The limit of a category shows the name of its category in the current language. The user can switch it off, change its budgets, and add other sites, apps, and categories. The user cannot rename it, remove it, or take its own category out of it. A limit that the user made stays fully editable and removable.
- Disabled limits stay visible but never authorize enforcement.

## Time windows

Daily budgets reset at local midnight. Weekly budgets use the Monday-based local week. After a timezone change, new samples use the new local date and existing samples keep theirs, so a clock change never rewrites history.

Deleting a limit does not delete usage samples. A recreated matching limit includes activity already recorded in the current window, so delete-and-recreate is not a hidden reset.

## Ownership

Accounting, totals, and enforcement are native and independent of WebView scheduling:

- **Desktop:** one serialized Rust owner observes selected applications, records intervals, derives exhaustion, publishes browser snapshots, and runs authorized closes. Settings read its cached projection and cannot start observations, submit intervals, or request closes.
- **Android:** the Guardian service observes and enforces selected packages, even if the app process is gone. A Rust publisher in the app process combines canonical and pending usage into shared totals and rule snapshots for Guardian. Guardian adds only later local observations on top.
- **Every device** adds the other devices' synced daily totals to its own recorded and pending usage. Each device publishes its own totals at most every five minutes while limits are read. It also publishes them at once on desktop exit, when Android moves to the background, and before a vault snapshot.

Every exhausted result is bound to the active database, the local window, and the exact persisted limit configuration. Editing a budget or its sources, changing vaults, crossing midnight, or a snapshot bootstrap invalidates older results. Missing, future-dated, or inconsistent results fail open. A snapshot copy waits a bounded time for captured usage to reach device-local storage, or cancels.

### Bounded reads

A read counts only the sources a budget can count, and cannot fail because of what another device wrote.

- A read stops at a bounded number of rows, fewer when its website rules have many different lengths. The bound counts rows before the budget filter, so totals for anything else cannot slow it.
- Past the read or matching bounds, the window keeps this device's usage first, then the most recent days, in a deterministic order, and logs one diagnostic per local date. A very large flood can push out other devices' totals but not this device's usage. Totals can run low but never stop enforcing.
- When a read fails, desktop app closes and Android enforcement continue on the last good totals of the same rules, vault, and date. Android adds what its own counters gained since that read, once. Without such totals, desktop limits wait for the next good read, and Android counts only its own mobile app usage.
- Browser limit snapshots and the desktop Settings projection keep their real read time and age out, never refreshed from cached totals. Browser limits then wait for the next good read, and Settings shows budgets as unavailable.

### Invalid rows

One bad row cannot switch off every budget.

- Load skips a limit with no entries and no categories, because its categories are separate rows that can arrive later.
- Sync admission refuses a limit with an oversized name. It refuses an entry whose id is not a rule id or repeats another, or that has no usable source (none set, blank or oversized text, or an invalid package).
- Load skips any such row that arrives another way. The limit count and entry caps count only the limits that load assembles, so skipped rows never block saving a new limit.
- Sync admission refuses a usage total dated off the calendar, and the usage read skips any such row.
- If the configuration still fails to parse, desktop and Android turn limits off, log it once, and keep phase enforcement and valid rules running. Desktop closes for a budget stay refused meanwhile.

## Counting integrity

Usage is evidence, so it must never be double-counted or invented:

- Samples carry stable identities that retries, compaction, and acknowledgement keep, so a retry cannot count usage twice.
- Draining spooled or journaled usage into the device's usage record, and acknowledging it, retry until both succeed. The record ignores samples it already holds.
- Intervals use monotonic elapsed time and split at actual local midnights, including daylight-saving changes. Long gaps and clock discontinuities produce no inferred usage.
- A full device-local spool or journal fails explicitly and stops capturing new usage instead of dropping or clamping it.
- The device-local spool carries a schema version shared by the app and the browser host. A spool of another version is replaced and its pending rows are discarded, because it is a short-lived queue, not a source of truth.
- A device writes only its own daily totals, and a total never shrinks, so a retried or reordered sync cannot lower or double another device's usage.
- Samples dated more than one day past the device's UTC date, or before the retention window, are not counted, so a wrong clock cannot displace real days.

## Browser counting

Browser usage counts the active HTTP or HTTPS tab while its window is focused, including passive reading and fullscreen video. Background tabs and windows, locked browsers, extension pages, and unsupported URLs do not count. Samples contain normalized host, elapsed time, local date, and bounded timing, never full URLs, query strings, page text, playback state, or input.

## Android counting

Android counts selected packages while their activities are visible and the screen is interactive and unlocked, including passive use. Split-screen and picture-in-picture can count every visible selected package. Samples contain package identity, label, elapsed time, local date, and bounded timing, never screen content, text, taps, notifications, or unselected app history. Entries without a package identity are shown but must be reselected before Android enforcement can trust them.

## Desktop counting

Desktop counting prefers the foreground application where the operating system exposes it: Windows foreground windows, macOS frontmost applications, Linux X11 active windows, and Wayland compositor protocols that expose focus. Linux observations use application classes, process names, or compositor app IDs, never window titles.

On Wayland sessions without foreground visibility, a selected app may count while its safely matched process is open, labeled as open-app time, not focused use. If neither is available, the source is unavailable and accumulates nothing.

## Enforcement

- **Browser:** matching top-level pages redirect to the block page, which names the limit, says whether its daily or weekly time was reached and when the site returns, and offers no bypass.
- **Android:** an exhausted package returns the user Home and posts a rate-limited notification that links to the limit settings.
- **Desktop:** apps close only where a safe close adapter exists, after the backend revalidates the exact enabled limit, linked entry, current total, app identity, protected-app policy, and observation freshness. Anything stale, removed, disabled, mismatched, or no longer exhausted performs no close.

## Presentation

Each budget shows used and available time with a stacked, labeled source breakdown. Limits with both budgets show separate groups. Unavailable adapters, stale permissions, and entries that need reselection are explicit. Missing native budgets show an unavailable state, never inferred zero usage. Batching can delay the newest interval slightly, so presentation does not imply second-level precision.

## History and privacy

Usage samples stay on the device that recorded them. Only one daily total per source and device syncs. Usage history supports totals and configuration guidance without becoming an activity diary.

Retention keeps 400 days, far beyond the weekly budget window, so yearly trends survive while storage stays bounded. Older samples are pruned when new usage is recorded. Daily totals from other devices are kept, but reads cover only the retention window.

Status: real desktop lifecycle and Android background and process-restart acceptance are pending.
