# Unsafe Rust

Unsafe Rust is an exception in Ganbaru. It is allowed only at a reviewed native, foreign-function, or operating-system boundary where safe Rust cannot keep the required behavior. This page sets the policy and lists every retained boundary with its safety invariants. The [`unsafe` keyword](https://doc.rust-lang.org/stable/reference/unsafe-keyword.html) creates proof obligations that the compiler does not check. A call to an upstream `unsafe` function does not move them upstream: Ganbaru stays responsible for arguments, ownership, lifetime, aliasing, threads, callbacks, and cleanup at every call.

## Scope

This page covers tracked, repository-owned Rust: libraries, binaries, platform-gated modules, tests, examples, build scripts, and tracked generated Rust. It includes unsafe blocks and functions, unsafe traits and implementations, external blocks, unsafe attributes, assembly, raw-pointer operations, and unsafe code that repository macros emit.

[Dependency audits](dependency-audits.md) records dependency-owned unsafe code, RustSec findings, and audit exceptions. The copied crates under `third-party/` count as dependencies. A clean dependency audit does not prove first-party unsafe code sound, and the reverse is also true.

These have no first-party unsafe code: build scripts, examples, tracked generated Rust, `ganbaru-native-messaging`, `ganbaru-sync-firewall`, `ganbaru-package-update`, `ganbaru-sandbox`, and `ganbaru-dictation`. There are no unsafe traits or implementations, no inline assembly, and no macros that emit unsafe code. The only unsafe attributes are the `export_name` attributes on the Android JNI callbacks and the background sync entry below.

## Policy

- Prefer a safe standard-library, workspace, or already-approved upstream API when it keeps the same behavior and security properties. Do not replace descriptor-relative, no-follow, atomic, or process-tree behavior with a weaker path-based or single-process operation only to remove `unsafe`.
- Keep each unsafe operation in the smallest practical private wrapper. Expose a safe interface only when the wrapper establishes every unchecked requirement itself. A public `unsafe fn` needs rustdoc with a `# Safety` section and a reason why a safe interface is impossible.
- Put a `// SAFETY:` comment directly on every unsafe block or operation. State the concrete local proof: pointer validity and alignment, initialized output, buffer capacity, handle ownership, callback lifetime, thread affinity, or balanced cleanup. A restated API name or "reviewed" is not a proof.
- Declare every foreign block as `unsafe extern`, with the exact ABI and signatures from the authoritative native headers. The [Rust Reference](https://doc.rust-lang.org/stable/reference/items/external-blocks.html) explains why a correct declaration is itself an unsafe obligation.
- Before you construct a Rust reference or owned value, check null pointers, invalid handles, return codes, initialized lengths, integer conversions, and sentinel values. Transfer native ownership exactly once. Prefer RAII types such as `File`, `OwnedFd`, and `OwnedHandle`.
- Foreign callbacks must not unwind across the ABI boundary. Captured state must outlive registration. Shared state must be synchronized. Unregistration must happen before the last referenced allocation is released. Leak a caught panic payload instead of dropping it, because its destructor can panic again and restart the unwind.
- Treat platform documentation as part of the proof. Review upstream versions when an invariant depends on the representation or callback behavior of Tauri, Wry, `windows`, `objc2`, SQLx, libc, or another binding.
- Add focused tests for the success, failure, cleanup, and race-sensitive behavior of the safe wrapper. Tests support a proof but do not replace it. Compile and validate platform-gated boundaries on the owning target.

Six libraries own retained boundaries: `ganbaru-tauri-app`, `ganbaru-chat`, `ganbaru-chat-providers`, `ganbaru-system-typing`, `ganbaru-mobile-notifications`, and `ganbaru-mobile-media`. The `companion` test of `ganbaru-server` owns one more. They deny `clippy::undocumented_unsafe_blocks` and `unsafe_op_in_unsafe_fn`. These lints enforce local structure, but they do not prove a safety comment correct.

The workspace denies `unsafe_code`, and every member inherits workspace lints. Each owned module below allows it with `#![allow(unsafe_code, reason = ...)]`. When the boundary is one function in a larger safe module, the allowance is on that function. `pnpm -w run check:unsafe` fails in these cases:

- An allowance appears in a file that this inventory does not own.
- A member stops inheriting the deny.
- An owned path no longer exists.

New unsafe code therefore needs an inventory entry in the same reviewed change.

## Review method

1. Enumerate every tracked `.rs` file, including tests, examples, build scripts, and generated sources.
2. Search for unsafe syntax and related operations: split token forms, `extern` blocks, callback types, unsafe attributes, raw pointer creation or dereference, `MaybeUninit`, `from_raw` transfers, inline assembly, FFI declarations, and macro input that can produce unsafe tokens.
3. Separate comments, strings, fixtures, and dependency paths from executable first-party code.
4. Read the full control flow around each result, error path, callback, ownership transfer, and destructor, including safe callers. A safe wrapper must not admit invalid inputs.
5. Compare the code with primary Rust, operating-system, library, and framework contracts. Classify each mechanism as removed, retained, or replaceable when a named upstream capability stabilizes.

## Retained boundary inventory

### Android Focus authority callbacks

**Owned module:** `crates/ganbaru-mobile-notifications/src/authority.rs`.

**Contract:** Two private JNI symbols match Kotlin's static `NativeFocusAuthority.isCurrent(long, long, long)` and `NativeFocusAuthority.isProcessCurrent(long)`. Tauri's asynchronous plugin bridge cannot give this synchronous check.

- Notification delivery and the app-private authority provider use `isCurrent`. It rejects superseded native revisions before Guardian publishes a phase or a completion.
- Revocation and language-copy updates use the process check. It still works after phase authority is cleared, so an older process cannot cancel a newer phase or overwrite newer copy.
- Guardian passes only the native process nonce, plus the publication generation and execution revision for phase admission. The nonce is a positive value from the app's secure random source. It is an identity fence, not a credential.

**Safety invariants:**

- The unsafe attributes only fix symbol names per [JNI naming](https://docs.oracle.com/en/java/javase/21/docs/specs/jni/design.html). The bodies are safe Rust.
- The two JNI pointers are opaque. Rust never dereferences or retains them, and no JNI reference crosses the boundary.
- Inputs follow [JNI primitive types](https://docs.oracle.com/en/java/javase/21/docs/specs/jni/types.html).
- One process-lifetime checker is installed before delivery starts.
- Invalid input, absent registration, revoked ownership, expired leases, and callback panics fail closed.
- The process check invokes no application callback and cannot unwind.
- Shrinker rules keep the class and method names. Kotlin reports unloaded callbacks as unavailable.

**Replacement trigger:** The Tauri mobile bridge gains an equivalent synchronous, native-source check at the Guardian publication boundary.

**Required validation:** Invalid input, absent or duplicate registration, revision replacement, process identity mismatch, revocation without an active phase, restarted processes with coincident counters, and late old-process cancellation. ARM64 compilation, with inspection of the shared-library exports and Kotlin signatures. Physical cross-process notification acceptance is a separate Android check.

### Android Music delivery callback

**Owned module:** `crates/ganbaru-mobile-media/src/authority.rs`.

**Contract:** A private JNI symbol matches Kotlin's static `NativeMusicAuthority.isCurrent(long)`. The Media3 bridge checks the native owner right before it consumes a queued decoder effect, and again after asynchronous document resolution. Deliveries are volatile and live only in the registry's process, so process exit destroys both the queue and its authority. Positive delivery IDs never repeat within a process.

**Safety invariants:** The JNI shape is the same as for the Focus callbacks: an exact [exported name](https://doc.rust-lang.org/reference/abi.html#the-export_name-attribute), opaque unretained JNI pointers, primitive inputs, and no JNI reference crossing. Checks do no vault filesystem I/O. They fail closed on unavailable ownership locks, expired leases, a changed Focus phase or mode, a canceled delivery, or a newer vault lifecycle revision. All checker panics are contained.

**Replacement trigger:** The Tauri mobile bridge supplies an equivalent synchronous check at SDK consumption and asynchronous source admission.

**Required validation:** Absent or duplicate registration, invalid IDs, live revocation, panic-on-drop payloads, late acknowledgement, cancellation during SDK execution, delayed source lookup, phase changes, ownership I/O contention, and freeze/resume replacement. ARM64 compilation with export and signature inspection. Physical stalled-thread, slow-provider, service destruction, and snapshot copy acceptance is separate.

### Android background sync entry

**Owned module:** `apps/client/src-tauri/app/src/runtime/android_sync.rs`.

**Contract:** Two JNI symbols serve the WorkManager sync worker. The boundary lives in the app composition root because it calls the sync service and the phone notifications. Tauri's asynchronous plugin bridge cannot reach Rust from a worker whose process has no webview.

- One symbol matches Kotlin's static `SyncNative.runPass(String, String?): String?`. The worker calls it to run a headless sync pass for the app config directory, optionally with discovered coordinator records. It gets a small JSON outcome.
- The second symbol, exported as `Java_org_opengrimoire_ganbaru_mobile_sync_SyncNative_registerKeystore`, matches Kotlin's static `SyncNative.registerKeystore(SyncKeystore)`. The plugin and the worker call it once per process after they load the library. Rust then seals key files with the Android Keystore through that object.

**Safety invariants:**

- The unsafe attribute only fixes the [exported name](https://doc.rust-lang.org/reference/abi.html#the-export_name-attribute). The body is safe Rust over the transparent wrappers of the `jni` crate, so the signatures match `(JNIEnv*, jclass, jstring, jstring) -> jstring` and `(JNIEnv*, jclass, jobject) -> void`.
- Rust keeps the registered object only as a `jni` global reference with the Java VM handle. Later key store calls attach the thread and run inside a bounded local frame through safe `jni` APIs.
- Local references are used only during the call, and none are retained. A null key store object is refused.
- String lengths are checked in UTF-16 units before copying and in bytes after. The config directory is at most 4 KiB and must be an absolute path. The records JSON is at most 16 KiB and 16 records, with bounded fields. Invalid input fails without running a pass.
- The dialer sees provided records only for the duration of the pass.
- Every panic is contained and its payload is leaked. The worker treats a `null` result as a failed pass.
- Shrinker rules keep the class and method names.

**Replacement trigger:** Tauri offers a supported way to run Rust from Android background work without a webview.

**Required validation:** Linux host tests through the platform-neutral wrapper cover config directory and records bounds, invalid record fields, outcome mapping, bounded repeated passes, record scoping, and panic-on-drop payloads. Separate checks cover ARM64 compilation with export and signature inspection, the instrumented Keystore round trip from a WorkManager worker, and physical background sync acceptance.

### Descriptor-relative Unix filesystem operations

**Owned modules:** `crates/ganbaru-chat/src/workspace/files/platform/unix.rs` and `crates/ganbaru-chat-services/src/execution_environment.rs`.

**Contract:** These modules use the POSIX [`openat`](https://pubs.opengroup.org/onlinepubs/9799919799/functions/open.html), directory-stream, metadata, unlink, and rename families, plus the Linux, Android, and Apple atomic no-replace and exchange extensions, so authorization stays relative to already-open directory descriptors. Stable `std` lacks descriptor-relative traversal, no-follow inspection, and atomic replacement, and path prechecks would bring back symlink and rename races. Android calls the `renameat2` system call directly, because the bionic symbol is newer than the minimum API level. On an unsupported kernel the change fails closed and never falls back to a weaker path sequence.

**Safety invariants:**

- Every name is one validated component with no NUL, separator, absolute form, `.`, or `..`.
- Parent descriptors stay live for each call.
- Creation mode is supplied exactly when creation flags require it.
- Each successful descriptor has one Rust owner.
- `fdopendir` gets an owned duplicate, and the stream stays exclusive. Each `readdir` name is copied before the next call.
- On Linux, Android, and Apple, errno tells end of stream apart from failure. Other Unix targets report directory streams as unsupported.
- Output counts as initialized only after a successful call.
- After an exchange, the installed entry must match the identity and revision of the prepared file, and the displaced entry must match the original. Only then does the displaced entry supply permissions or become a rollback candidate.

**Accepted residual:**

- Authorization verifies the working-folder identity. The file service later reopens the stored root path, but it does not carry the original handle or revalidate it. A same-user replacement of the root directory can cross that interval. Traversal below the root stays descriptor-relative and no-follow.
- Rollback and cleanup are path-based after the verifying handle closes. A concurrent same-user writer can cause a recovery error with preserved artifacts. In a narrow window, it can also get a substituted object deleted while cleanup reports success.
- Failure paths keep identity-uncertain artifacts instead of unlinking them.

Closing these gaps needs an opened-root capability, plus an exact-object deletion primitive or a serialized directory owner.

**Replacement trigger:** Stable Rust or an approved safe dependency provides the same descriptor-relative, no-follow, metadata, and atomic replacement guarantees on supported Unix targets.

**Required validation:** End-of-directory and error results, repeated open and drop, non-UTF-8 names, symlinks, special files, parent replacement races, stale revisions, permission preservation, atomic rollback, and each platform's rename variant on its owning target. Android validation uses the declared minimum API level and covers an unsupported-kernel result.

### Windows filesystem identity and atomic replacement

**Owned modules:** `crates/ganbaru-chat/src/workspace.rs`, `crates/ganbaru-chat/src/workspace/files/platform/windows.rs`, and `crates/ganbaru-chat-services/src/execution_environment.rs`.

**Contract:** These Win32 calls have no safe equivalent. Safe by-handle metadata is still [unstable](https://github.com/rust-lang/rust/issues/63010), and no safe operation keeps the replacement contract.

- [`GetFileInformationByHandle`](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfileinformationbyhandle) gives directory identity.
- [`GetFileInformationByHandleEx`](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex) gives full file identity.
- [`ReplaceFileW`](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew) gives atomic replacement.
- [`MoveFileExW`](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw) without replacement flags gives fail-closed moves.

Temporary, backup, and recovery names carry a 256-bit token from the safe system random source, so naming needs no unsafe call.

**Safety invariants:**

- The owning `File` keeps every borrowed handle live. Invalid handles and failed output initialization are rejected.
- Persisted identity is the volume serial number and 64-bit file index from [`BY_HANDLE_FILE_INFORMATION`](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/ns-fileapi-by_handle_file_information), separated by authorization domain.
- Replacement verifies the full 128-bit [`FILE_ID_INFO`](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info) identity and content revision of each file through the same handle. It succeeds only when the installed target is the prepared object and the backup is the expected original.
- Reparse points are rejected where a directory must be physical.
- UTF-16 buffers reject interior NUL, are terminated, and stay live for each call.
- Backup names carry an independent 256-bit random token. RNG failure is checked before any destructive call.
- All files stay inside the validated parent. Every documented partial-success result is handled, and an uncertain state is never reported as committed.

**Accepted residual:**

- Microsoft does not guarantee that the 64-bit file index is unique on ReFS. A switch of persisted identity to `FILE_ID_INFO` would invalidate stored working-folder and Git storage identities. Do not describe ReFS working folders as fully supported until a versioned migration or explicit rebind contract exists.
- Descendant opens are path-based after authorization, and `ReplaceFileW` is not a compare-and-swap, so the same-user race classes of the Unix entry also apply. Failure paths keep uncertain artifacts.

**Replacement trigger:** Stable by-handle metadata and a safe atomic replacement API with the required identity width, reparse-point behavior, and failure semantics.

**Required validation:** NTFS identity stability, distinct authorization domains, reparse and interior-NUL rejection, replacement success, content verification, partial failures, rollback, RNG failure, generated-name collisions, and no-replace moves onto an existing destination. A future `FILE_ID_INFO` migration must cover ReFS and rebind behavior.

### Provider process trees and native process probes

**Owned modules:** `crates/ganbaru-chat-providers/src/process.rs`, `crates/ganbaru-chat-providers/src/opencode/tests.rs`, `crates/ganbaru-chat-services/src/tests/process.rs`, and `crates/ganbaru-chat-services/src/tests/process_windows.rs`.

**Contract:** Unix process-group methods are [unstable](https://github.com/rust-lang/rust/issues/141975), and stable Windows `Child` does not expose the [main-thread handle](https://github.com/rust-lang/rust/issues/96723).

- POSIX [`kill`](https://pubs.opengroup.org/onlinepubs/9799919799/functions/kill.html) on a negative process-group ID stops Unix providers.
- ACP terminals observe the exit of their command with [`waitid`](https://pubs.opengroup.org/onlinepubs/9799919799/functions/waitid.html) and `WNOWAIT`. The leader stays unreaped until the terminal is released, so its group ID stays reserved while background descendants can still get signals.
- Windows providers use [job objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects), suspended creation, and Tool Help thread enumeration.
- Test probes use native liveness checks to verify descendants, not only the leader.
- Short-lived Git and hosted CLI runs (`crates/ganbaru-chat/src/git/hardened.rs`) claim the same trees through a standard-library variant. Its Windows job does not kill on close, so credential caches and signing agents that a successful command leaves behind keep running. Timeouts and cancellation terminate the job or process group explicitly.

**Safety invariants:**

- A process-group ID is greater than one and representable before negation, and only a fixed signal allowlist reaches `kill`, so zero and `-1` can never be targets.
- `ESRCH` means already stopped.
- A numeric group ID is not a kernel capability, so provider processes and Git trees keep a narrow ID-reuse race after reaping.
- An ACP terminal tree is retired before its leader is reaped, under the lock that every signal holds, so it never signals a reused ID.
- The unreaped wait passes a zeroed `siginfo_t` borrowed only for the call and selects one child by `P_PID`. It reads the status member only for a `CLD_EXITED` result.
- On Windows, the child stays suspended until it is assigned to an owned job. For provider trees, the job kills descendants on close. For Git trees, explicit `TerminateJobObject` kills them while the job handle is still owned.
- Handles are checked and transferred to one RAII owner.
- The thread handle is revalidated against the child before `ResumeThread`, which must report the expected suspend count.
- Test probes tell timeout, exit, failed waits, and unexpected statuses apart. They are not production capabilities.

**Replacement trigger:** Stable standard-library process-group signaling, tree termination, and main-thread ownership with the same descendant and cleanup guarantees.

**Required validation:**

- A Unix fixture starts a real descendant, stops the group, and polls to `ESRCH`.
- ACP terminal fixtures prove that exited and signaled leaders stay unreaped until release and are then reaped with the tree retired. They also prove that a retired tree never gets a signal. The Apple `si_status` field read is not yet validated on macOS.
- Windows validation proves that job closure stops descendants, and covers Tool Help and resume errors.
- Probes cover permission-denied and failed waits.
- The Git variant has a Unix deadline fixture that proves descendants are stopped. Its Windows validation is pending: explicit job termination, and survival of detached helpers after success.

### Windows desktop integration

**Owned modules:** `apps/client/src-tauri/app/src/benchmark/memory.rs`, `crates/ganbaru-distractions-services/src/foreground/windows.rs`, `apps/client/src-tauri/app/src/music/media_controls/windows.rs`, `crates/ganbaru-focus-services/src/idle.rs`, and the Windows portion of `apps/client/src-tauri/app/src/pomodoro/overlay/enforcement.rs`.

**Contract:** Win32 process enumeration and memory queries, foreground window and process inspection, close messages, low-level keyboard hooks, execution-state and idle APIs, and system media transport controls interop. Primary contracts: [Tool Help snapshots](https://learn.microsoft.com/en-us/windows/win32/api/tlhelp32/nf-tlhelp32-createtoolhelp32snapshot), [`LowLevelKeyboardProc`](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc), [`SetWindowsHookExW`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowshookexw), [`GetLastInputInfo`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getlastinputinfo), and [SMTC `GetForWindow`](https://learn.microsoft.com/en-us/windows/win32/api/systemmediatransportcontrolsinterop/nf-systemmediatransportcontrolsinterop-isystemmediatransportcontrolsinterop-getforwindow). Tauri and stable Rust do not expose these capabilities with the same semantics.

**Safety invariants:**

- Handles and output structures are initialized, validated, and RAII-owned. Buffer lengths match allocations. Return values gate which outputs are read.
- A foreground `HWND` and process identity are revalidated right before a close request. This check and the close are still treated as non-atomic.
- The keyboard hook runs on its installing thread, accepts only documented layouts, never unwinds, returns promptly, and always delegates unhandled events.
- Hook installation reports a rejection. The hook thread cannot block forever after stop.
- Overlay creation, reconciliation, replacement, close, and shutdown share one lifecycle barrier. Main-thread waits run off the UI thread. Process exit and restart wait for overlay cleanup.
- SMTC callbacks run inside an unwind barrier.
- Power requests and media objects have balanced lifetimes.
- An idle-query failure is an unavailable reading, not proof of activity.

**Replacement trigger:** A safe Tauri, standard-library, or `windows` wrapper with equivalent ownership, callback, and failure behavior, per operation.

**Required validation:** On Windows: structure initialization and failed calls, process sampling cleanup, foreground identity changes, keyboard modifier transitions and blocked chords, hook shutdown, idle failure, balanced execution state, SMTC creation for valid and stale windows, callback panics, overlapping lifecycle operations, reconciliation during close, and process exit and restart with an active overlay.

### Windows typing into other apps

**Owned modules:** `crates/ganbaru-system-typing/src/windows.rs`.

**Contract:** Dictation reads the focused text field through UI Automation and types characters into it. Primary contracts: [`IUIAutomation`](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nn-uiautomationclient-iuiautomation), [`CoInitializeEx`](https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-coinitializeex), [`SendInput`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput), [`GetGUIThreadInfo`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguithreadinfo), and [`GetAsyncKeyState`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getasynckeystate). Tauri and stable Rust do not expose these capabilities. An input simulation crate wraps only the typing, and adds a dependency that can press any key.

**Safety invariants:**

- COM starts and stops on one thread. The type that owns it cannot leave that thread, and every interface is released before COM stops.
- Each interface is requested with the pattern or class that it belongs to. An absent one is an error, not a null reference.
- Input structures are complete, and their size and count match the array. Windows keeps no pointer after a call.
- Window handles serve only as identities and are never dereferenced.
- The module registers no callback or hook.
- A write sends only characters, never key codes. It first checks that no shortcut key is down, and that the focus is still on the same text that is not a password.

**Replacement trigger:** A safe `windows` or standard-library wrapper for UI Automation and keyboard input.

**Required validation:** On Windows: start and stop on one thread, fields of classic, WinUI, browser, and Electron apps, password fields, a focus change during a write, characters outside the keyboard layout, held modifier keys, and an app that does not answer.

### Native webview and window bridges

**Owned modules:** `apps/client/src-tauri/app/src/chat/preview/capture.rs`, the preview page request bridges in `apps/client/src-tauri/app/src/chat/preview/page_requests/` (`webview2.rs`; `webkit.rs` is safe but follows the same containment), and the macOS window portion of `apps/client/src-tauri/app/src/pomodoro/overlay/enforcement.rs`.

**Contract:** Tauri's [`with_webview`](https://docs.rs/tauri/latest/tauri/webview/struct.Webview.html#method.with_webview) gives a platform handle on the main thread. WebView2 [`CapturePreview`](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2?view=webview2-1.0.1462.37) and WebKit [`takeSnapshot`](https://developer.apple.com/documentation/webkit/wkwebview/takesnapshot%28with%3Acompletionhandler%3A%29) then cross COM or Objective-C interfaces.

- Linux capture uses the safe WebKitGTK method. Its completion closure still runs through a foreign non-unwind trampoline, so it follows the same containment policy.
- Preview page permission requests and script dialogs use the WebView2 `PermissionRequested` and `ScriptDialogOpening` events with deferrals. On Linux they use the WebKitGTK `permission-request` and `script-dialog` signals.
- Tauri and Wry have no safe portable capture API, permission or dialog hook, or typed native-window operation for these uses.
- The engine's own dialogs are not used, because they cannot name the thread or reach the model action that triggered them.

**Safety invariants:**

- Native objects are non-null and of the expected type. They are live for each synchronous use and retained for asynchronous callbacks.
- Calls stay on the main thread.
- Held page requests live in a main-thread map. They are event arguments with their deferral, or WebKit request objects. Each is answered exactly once. A request is refused when it is dropped unanswered or when its tab or thread closes.
- Default WebView2 script dialogs are disabled only after the dialog handler is registered.
- COM streams are owned, bounded before allocation, and rewound before reading. They never report more bytes than the destination holds.
- Every request resolves exactly once. All completion bodies run inside an unwind barrier.
- Objective-C image and error pointers are checked before dereference.
- A Tauri window pointer is borrowed only while its window is live.
- macOS presentation options use overlapping leases. Only the final guard restores the original state.

**Replacement trigger:** Tauri, Wry, WebView2 bindings, or `objc2` provide safe typed operations preserving asynchronous ownership and main-thread behavior.

**Required validation:** On Linux, Windows, and macOS: capture success, immediate and callback failure, panic containment, webview teardown, and exactly-once completion. On Linux and Windows: each permission kind and dialog kind answered allow and refuse, prompt text, leave-page confirmation, and refusal of held requests on tab, thread, and app close. On Windows, oversized and short streams. On macOS, window setup and teardown including rapid replacement with overlapping guards.

### macOS IOKit power assertions

**Owned module:** The macOS power portion of `apps/client/src-tauri/app/src/pomodoro/overlay/enforcement.rs`.

**Contract:** Pomodoro display and system wake locks use [`IOPMAssertionCreateWithName`](https://developer.apple.com/documentation/iokit/1557134-iopmassertioncreatewithname) and its release API. Stable Rust and Tauri provide no equivalent assertion ownership.

**Safety invariants:** Declarations match the C ABI. Live Core Foundation strings stand in for the assertion-type macros, not nonexistent symbols. An assertion ID is read only after successful creation, owned by one guard, and released once. When the display assertion succeeds and the system assertion fails, the guard keeps display-only behavior until stop. A release failure is reported, and the ID is not reused.

**Replacement trigger:** A maintained safe API with distinct display and system assertions, explicit creation errors, and RAII release.

**Required validation:** On macOS: both assertion types, display-only fallback, repeated start and stop, release failure, and process cleanup.

### Unix hostname

**Owned module:** `crates/ganbaru-chat-services/src/terminal.rs`.

**Contract:** Terminal labels call POSIX [`gethostname`](https://pubs.opengroup.org/onlinepubs/9799919799/functions/gethostname.html) through libc while the standard-library hostname API is [unstable](https://github.com/rust-lang/rust/issues/135142).

**Safety invariants:** The buffer is writable for exactly the supplied length. The return code is checked before reading. Output with a NUL terminator or a full buffer is accepted and converted with bounded lossy UTF-8. Empty output, or output with control characters, is rejected.

**Replacement trigger:** A stable standard-library hostname API.

**Required validation:** NUL-terminated, full-length, invalid UTF-8, empty, control-character, and failed-call results through a testable parser.

### Test-only SQLite statement tracing

**Owned module:** `crates/ganbaru-db/src/test_support/sql_trace.rs`, compiled only for tests and the `test-support` feature.

**Contract:** First-use contract tests, the scale guards, and the Chat read tests install [`sqlite3_trace_v2`](https://www.sqlite.org/c3ref/trace_v2.html), because SQLx exposes no safe statement-trace hook. They call one wrapper and add no unsafe code. This boundary must never enter production behavior.

**Safety invariants:**

- SQLx holds the connection lock while the hook changes.
- Every traced pool holds at most one connection and installs and removes the hook through it. The traced pools are in-memory fixtures and the seeded vault of the plan guard. This is not a general pool-safe abstraction.
- On normal completion, the context outlives unregistration, and the raw `Arc` reference is balanced once. Cancellation leaks that reference on purpose, because SQLite can still hold the pointer.
- The callback checks every pointer before borrowing and copies SQL before the native lifetime ends. It synchronizes shared state, ignores a poisoned counter instead of unwinding, and contains every panic.

**Replacement trigger:** SQLx exposes a safe trace callback with explicit registration lifetime and cleanup.

**Required validation:** Statement classification, install and remove cycles, callback error isolation, pool teardown, and cancellation safety.

### Test-only calls of the companion escape checks

**Owned module:** `crates/ganbaru-server/tests/companion/syscall.rs`, compiled only for the `companion` test.

**Contract:** The escape checks must try what the confinement of the companion process refuses: debugger attachment, reading the memory of another process, executable memory, a plain fork, and [system calls](https://man7.org/linux/man-pages/man2/syscalls.2.html) with arguments that are not valid. They must also keep the descriptors they inherit out of the processes they start. `rustix` and the standard library offer no safe function for them. The shipped server has no first-party unsafe code.

**Safety invariants:**

- The general wrapper passes minus one for every argument, so the kernel has no valid address, descriptor, or process to act on. Its table holds no call that changes the memory map or ends the process.
- Memory of another process is read only into a buffer that stays mutably borrowed, with its own length.
- The forked copy of a process with one thread calls only `_exit`.
- Mapped memory is private, is never read, written, or run, and is unmapped with the length it was mapped with.
- The call that keeps inherited descriptors out of started programs only sets their close-on-exec flag. It closes nothing in the process that makes it.

**Replacement trigger:** Safe `rustix` functions for these calls.

**Required validation:** The escape checks themselves. Every call first works without confinement.

## Platform validation gaps

Linux-host tests and Android ARM64 checks cover much of the inventory. Windows and macOS boundaries still need compilation and native tests on correctly provisioned hosts. The WebView2 page request bridge was type-checked and linted for the Windows target against the locked `webview2-com` bindings, outside the app crate. Its runtime acceptance is pending. Linux-host tests do not replace runtime acceptance on the owning platforms for capture, keyboard hooks, system media, power, window lifecycle, and process exit. Neither `pnpm -w run validate` nor `validate:full` replaces manual unsafe review.

Pull request CI runs clippy with denied warnings on a Windows runner. It covers every target of the crates that own Windows boundaries: `ganbaru`, `ganbaru-tauri-app`, `ganbaru-chat`, `ganbaru-chat-providers`, `ganbaru-native-messaging`, `ganbaru-dictation`, `ganbaru-system-typing`, and `ganbaru-voice-capture`. No CI job compiles the macOS boundaries: IOKit power assertions, macOS window presentation, and macOS foreground inspection. macOS is future platform work. Compile and lint those modules on a macOS host before any change to them merges. A macOS check job belongs with macOS platform delivery.

## Change discipline

A change that introduces or materially alters unsafe Rust must include:

1. The safe alternatives considered and the specific missing guarantee that requires the native boundary.
2. A minimal wrapper with concrete local `// SAFETY:` proofs for every operation.
3. Primary contract references and a review of initialization, pointers, sizes, ownership transfer, cleanup, callbacks, threading, and failure sentinels.
4. Focused tests for success, failure, cleanup, and race-sensitive behavior, plus validation on every affected native target.
5. An update to this inventory and its replacement trigger. A new dependency also requires the review in [Supply chain](supply-chain.md).
