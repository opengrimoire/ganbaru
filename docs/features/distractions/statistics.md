# Distraction statistics

Statistics show the recorded usage and block history of the distraction blocker as a dashboard. The dashboard is a read of existing data. It stores nothing.

Status: implemented in source. Physical acceptance on desktop and Android is pending.

## Entry points

Settings > Distractions has one Statistics button beside the configuration heading of each part of the blocker. Each button opens the general dashboard for its own scope.

| Tab | Scope |
| --- | --- |
| Usage limits | Sources that a usage limit counts, and the times a limit ran out |
| Browser | Websites that a category, a limit, or the website list names |
| Mobile apps | Phone apps that a category, a limit, or the app list names |
| Desktop apps | Desktop apps that a category, a limit, or the app list names |

Each blocked website, phone app, and desktop app in the lists also has a Statistics button. It opens a dashboard for that one rule. A website rule covers its host and the subdomains, without the exception hosts below it.

On a phone, the Browser and Desktop apps tabs are read-only, but their statistics stay available.

## Periods

The dashboard covers the last week, 30 days, 13 weeks, or 52 weeks, and each period ends today. The two short periods have one column for each day. The two long periods have one column for each 7 days. Every column shows the average time per day, so periods of different lengths use the same scale.

## Content

- Four summary figures: total time, daily average, busiest day or week, and times blocked.
- Time per day, stacked by service.
- Time by category, in a general dashboard of the Browser, Mobile apps, or Desktop apps tab when a category has usage.
- The most used services, with the kinds of place that each one was used in.
- One small chart for each usage limit, in the Usage limits scope.
- Time by kind of place and by device, when there is more than one.
- Time by day of the week.
- Blocks by decision, the most blocked services, and blocks by hour of the week.

The dashboard of one rule leaves out the lists that compare services.

Colors identify a service or a category. They do not grade the user. The dashboard has no score, no streak, and no ranking against other people, as the principles in the [Distraction blocker](README.md) require.

## Rules for history

**History is grouped when it is read.** The vault keeps usage by source and day, and block events by source and time. It does not keep the categories or limits that applied on each day. The dashboard groups the history with the rules that exist now. An edit to a limit or a category changes the groups, and it never changes the recorded history.

**Past budgets are not stored.** The dashboard cannot say that the user stayed in a budget on an earlier day. It draws the current budget as a reference line with the label "Limit now". It counts the days above that budget as guidance for the configuration, not as a record of failures. The times a limit ran out come from recorded block events, so they do not change when a budget changes.

**Missing data is not zero.** Usage exists only for the time that an adapter counted the source. Days before the first recorded usage show as "No data", and averages divide by the days with data. The comparison with the period before appears only when that whole period has data.

**Only selected sources appear.** A source appears when a category covers it, a limit counts it, or a block list names it. Other recorded hosts and apps stay out, so the dashboard does not become an activity diary.

**Reads are bounded.** A read covers at most the 400 days of retention and a fixed number of rows. When a bound cuts the read, the dashboard says that it shows part of the history.

Other devices contribute their synced daily totals and block history. See [Usage limits](usage-limits.md) for counting, retention, and privacy.
