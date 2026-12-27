# Expected gains

A GPUI interface should use less memory, mainly over a long day, and should behave the same on Linux and Windows. No Ganbaru prototype exists yet, so this document separates what we measured from what we expect. The [prototype](plan.md#stage-1-prototype) will replace these expectations with numbers.

## Memory

A webview app runs extra processes. On Linux, WebKitGTK uses a web process for the interface and a network process, beside the Rust process.

### What we measured

| Measurement on Linux | Total | Web and network processes |
| --- | --- | --- |
| Idle with an empty calendar, May 2026 | 326 MB | 214 MB |
| After launch with one year of data, December 2026 | 466 MB | Not split in this record |
| Added by each repeated round of use, December 2026 | 46 MB | 44 MB |

The two dates use different methods, so do not compare their totals. The December runs drew in software on a machine without a display. The [performance records](../performance/results.md) hold the full rows, and the [benchmark harness](../performance/harness.md) describes the methods.

The last row matters most. The JavaScript heap stays about the same size between rounds, so the growth is memory that WebKitGTK keeps outside it. We can reduce what we ask WebKitGTK to draw, but we cannot fix how it manages that memory.

### What we expect

- **Lower idle memory:** the web and network processes disappear while no preview is open.
- **Less growth over a day:** the app controls the lifetime of its own interface state, text, and images.
- **A smaller saving than the web process:** GPUI needs its own memory for text, images, interface state, and graphics buffers. We do not know that number yet.

While a browser preview is open, a web engine runs again and part of the saving goes away.

## Speed

We expect these improvements but have not measured them:

- Interface code calls the domain crates directly. Large lists do not cross a JSON boundary between Rust and JavaScript.
- The app draws with the GPU and has no HTML layout or CSS cascade to compute.
- Startup does not wait for a web engine and a JavaScript bundle.

Slow database queries and background work stay slow in any interface, so work on them continues in the domain crates.

## Consistency

The app now draws with WebKitGTK on Linux and WebView2 on Windows. Each engine has its own bugs, media support, and update schedule. For example, WebKitGTK [leaves images out of paste events](../data/security/application-boundaries.md) and [reports a dropped file only as an address](../platforms/desktop/README.md#file-drops), so Ganbaru has native workarounds.

GPUI ships inside the app, so every user of a version gets the same interface code. Graphics drivers and window systems can still differ.

## Simpler development

- One language and one type system cover storage, logic, and interface.
- About 950 Tauri commands, their TypeScript wrappers, and their response validation can shrink to direct calls on desktop.
- The desktop interface needs no npm packages at runtime. The new Rust dependencies need their own review.
- Untrusted content reaches no HTML renderer outside the browser preview, which removes a class of script injection risks.

## Costs

- Interface changes need a Rust compile, which is slower than a web hot reload.
- GPUI has fewer ready components, examples, and contributors than the web.
- Accessibility needs explicit work on each control.
- While Android stays on Svelte, the project maintains two interfaces.
