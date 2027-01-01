# Windows preview test

Run `cargo run --locked -- RESULT.json [HOLD_SECONDS]` on a desktop session.

- The window shows a page at the right, GPUI text at the left, and an orange GPUI box that overlaps the page.
- The program writes `RESULT.json` and, beside it, `RESULT.png` (the picture of the page only).
- `HOLD_SECONDS` (default 5, at most 15) keeps the window open after the checks, so that the workflow can take a picture of the desktop. In that picture, the page hides the part of the orange box that is above it.
- The exit code is 0 when the required checks pass, and 1 when one fails. The program always ends within 55 seconds.
- Required checks: `loaded`, `script_value`, `script_changed_page`, `screenshot`. The checks `trusted_click`, `trusted_typing`, and `renderer_crash_survived` are information only, because they use the DevTools protocol.

On Linux, the program runs in an X11 display only to test the shared code. There the screenshot check fails, because `native_missing.rs` replaces the WebView2 calls.
