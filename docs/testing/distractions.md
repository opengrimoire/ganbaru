# Distraction blocker runtime acceptance

**Status: Partial.** Automated native accounting and enforcement coverage exists. The physical platform cases below are pending. Unit tests and source inspection do not establish operating-system or WebView lifecycle behavior. [Distraction blocker](../features/distractions/README.md) specifies the rules and limits.

The core requirement on both platforms: native code owns usage accounting and enforcement, so both keep working while the WebView is suspended. Stale context never authorizes a block. Stale context is an old rule, vault, phase, or day.

## Desktop

Use a disposable selected application and a separate protected application. Record the operating system, the display server or compositor, the rule, and the result.

- Suspend the WebView while a selected application stays open. Daily and weekly usage keep counting. An exhausted limit still closes the application. The UI catches up on return.
- While an interval is pending, disable a rule, switch vaults, or complete or abort a snapshot bootstrap. Old observations never close an application or republish an obsolete exhaustion.
- Suspend the system past the supported evidence gap. The gap does not count as usage.
- Verify foreground counting on X11, Windows, and supported compositors.
  - Where Wayland does not expose foreground identity, the app uses selected-process counting and its settings label.
  - Unsupported observation stays unavailable, and the app does not invent usage.
- Replace a selected process during a close attempt. The captured process identity does not authorize closing its replacement. The app never closes protected aliases.
- Exit and restart with pending evidence. The device-local spool survives and drains. Stale browser and phase snapshots do not authorize enforcement.
- Start with no vault, or with a deleted development vault. Observation waits for a valid selection. Idle observation does not create a spool.
- Run an enrolled device offline and reconnect. Repeat an exchange after an uncertain response. Totals stay consistent, without duplicate or lost usage.
- Suspend the WebView. Pomodoro-dependent blocking follows native Focus phase entry, pause, resume, completion, and expiry. A delayed phase publication after a run or vault change does not authorize enforcement.

## Android

Also run the distraction blocker cases in [Android acceptance](android.md#distraction-blocker).

- Suspend the WebView while the process and Guardian are available. Shared usage refreshes, and exhausted limits enforce.
- Usage recorded between native capture and rule application counts exactly once.
- During publication, disable or replace a rule, switch vaults, or complete or abort a snapshot bootstrap. An old capture never reinstalls the earlier rule snapshot.
- Delay Guardian IPC during configuration changes, vault replacement, and exit. Busy changes return a retry error. Vault replacement waits up to 30 seconds, then fails without replacing anything. Shutdown does not wait on the publisher.
- Remove the application process while Guardian remains. Local counting and retained enforcement continue.
- Interrupt an enrolled device's acknowledgement after the accepted cache commits. Totals stay consistent across retries and restart.
- Cross local midnight during a capture, and change the timezone. Old-window totals never authorize a new-window block.
- On a real runtime, verify these journal behaviors. JVM and Rust tests do not execute Android's SQLite or ContentProvider lifecycle.
  - Fresh journal creation.
  - Rejection of unsupported development journal schemas, which require an explicit app-data reset.
  - Checkpoint rollback.
  - Cross-process acknowledgement.

## Browser extension

Add the extension with the steps in Settings or the welcome tour, or load `extensions/chromium/` from a source checkout. The extension asks for no site access until the user turns on YouTube or Spotify music in its popup. Record the browser and its version.

- With no extension connected, the steps name the browsers on the computer. Load the shown folder: the same screen turns to connected without a restart of the app or the browser.
- Open, reload, and navigate to a blocked site. Each redirects the tab to the block page, which shows the site's favicon.
- Start a focus phase: already-open matching tabs redirect. End it: tabs on the block page return to their original addresses.
- The block page's close action closes its tab. An exhausted website limit blocks with the limit reason.
- Focused website time counts only for the active tab in the focused window.
