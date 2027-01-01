import { existsSync, readFileSync } from "node:fs";
import { createConnection, createServer } from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import {
  APPS,
  GPUI_IDENTIFIER,
  clockTicksPerSecond,
  excludedViews,
  parseDrmClient,
  processStartEpochMs,
  sumGraphicsMemory,
  ALLOWED_SYSTEM_SOCKETS,
  APP_RUN_ENV,
  APP_RUN_HARNESS_VERSION,
  APP_RUN_SOURCES,
  DEFAULTS,
  KEYRING_LAUNCHER,
  MEASUREMENT_VAULT_ID,
  REPORT_FILE,
  REQUEST_FILE,
  VAULT_APP_MARKER,
  VAULT_SCHEMA_VERSION,
  appRunRequest,
  appStateForVault,
  classifyProcess,
  emptyVaultMarker,
  coordinatorPort,
  formatSpread,
  holdPort,
  identityViewProblem,
  isolatedEnv,
  openingProblem,
  LaunchFailure,
  partialReason,
  retryLaunch,
  parseArgs,
  parseBusyTicks,
  parseProcStat,
  parseSmapsRollup,
  parseVoluntarySwitches,
  parseWalHeader,
  checkSocketPaths,
  renderLaunchRatios,
  renderMemory,
  renderTable,
  runFolders,
  sessionBusConfig,
  slope,
  spread,
  storedBuildProblem,
  sumMemory,
  summarizeNetworkCalls,
  groupNetworkCalls,
  tailLines,
  tourStepAt,
  unchangedTourSteps,
  walBytesWritten,
  walFrameMatches,
} from "./app-run.mjs";
import { broadwayEnv, parseDisplayNumber, screenSizeFrame, sessionDisplay, viewportProblem, xvfbEnv } from "./app-run-display.mjs";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../../..");
const syncProtocol = readFileSync(path.join(repoRoot, "crates/ganbaru-sync-network/src/protocol.rs"), "utf8");
const heldPort = coordinatorPort(syncProtocol);
const required = ["--binary", "bin/ganbaru", "--profile", "y4", "--work", "runs"];

describe("parseArgs", () => {
  it("resolves paths and keeps the long idle defaults", () => {
    const options = parseArgs(required, "/repo", "/home/me");
    expect(options).toMatchObject({
      binary: "/repo/bin/ganbaru",
      commit: null,
      profiles: ["y4"],
      work: "/repo/runs",
      repeats: DEFAULTS.repeats,
      idleMinutes: 30,
      cpuMinutes: 10,
      baseline: null,
      buildTarget: "/home/me/.cache/ganbaru-targets/app-run",
      binaries: "/home/me/.cache/ganbaru-targets/app-run-binaries",
      strace: false,
      keep: false,
      logGc: false,
    });
  });

  it("reads numbers, flags, and a baseline, ignoring the pnpm separator", () => {
    const options = parseArgs(
      ["--", ...required, "--repeats", "5", "--idle-minutes", "2", "--cpu-minutes", "1", "--calendar-week-steps", "0", "--baseline", "HEAD~1", "--allow-failed-views", "chat", "--strace", "--keep"],
      "/repo",
      "/home/me",
    );
    expect(options).toMatchObject({ repeats: 5, allowFailedViews: ["chat"], idleMinutes: 2, cpuMinutes: 1, calendarWeekSteps: 0, baseline: "HEAD~1", strace: true, keep: true });
  });

  it("keeps the run folder when it logs collections, because the log is the result", () => {
    expect(parseArgs([...required, "--log-gc"], "/repo", "/home/me")).toMatchObject({ logGc: true, keep: true });
  });

  it("refuses missing, unknown, and invalid arguments", () => {
    expect(() => parseArgs(["--profile", "y4", "--work", "w"], "/", "/h")).toThrow("either --commit or --binary");
    expect(() => parseArgs([...required, "--profile", "y9"], "/", "/h")).toThrow("unknown profile y9");
    expect(() => parseArgs([...required, "--fast"], "/", "/h")).toThrow("unknown option --fast");
    expect(() => parseArgs([...required, "--allow-failed-views", "settings"], "/", "/h")).toThrow("settings is not a view whose errors");
    expect(parseArgs([...required, "--allow-failed-views", "calendar,chat"], "/", "/h").allowFailedViews).toEqual(["calendar", "chat"]);
    expect(() => parseArgs([...required, "--repeats"], "/", "/h")).toThrow("--repeats needs a value");
    expect(() => parseArgs([...required, "--repeats", "--keep"], "/", "/h")).toThrow("--repeats needs a value");
    expect(() => parseArgs([...required, "--repeats", "0"], "/", "/h")).toThrow("--repeats 0 needs --strace");
    expect(() => parseArgs([...required, "--repeats", "1.5"], "/", "/h")).toThrow("integer");
    expect(() => parseArgs([...required, "--idle-minutes", "-1"], "/", "/h")).toThrow("integer");
    expect(() => parseArgs([...required, "--idle-minutes", "5", "--cpu-minutes", "6"], "/", "/h")).toThrow("cannot exceed");
    expect(() => parseArgs([...required, "--baseline", "a b"], "/", "/h")).toThrow("not a commit name");
  });

  it("allows no repeats for a run that only proves isolation", () => {
    expect(parseArgs([...required, "--repeats", "0", "--strace"], "/", "/h")).toMatchObject({ repeats: 0, strace: true });
  });

  it("builds a commit instead of taking a binary, never both", () => {
    const options = parseArgs(["--commit", "HEAD", "--profile", "empty,y4,empty", "--work", "w", "--build-target", "t"], "/repo", "/h");
    expect(options).toMatchObject({ binary: null, commit: "HEAD", profiles: ["empty", "y4"], buildTarget: "/repo/t" });
    expect(() => parseArgs([...required, "--commit", "HEAD"], "/", "/h")).toThrow("either --commit or --binary");
    expect(() => parseArgs([...required, "--profile", "empty,y9"], "/", "/h")).toThrow("unknown profile y9");
    expect(() => parseArgs(["--commit", "-x", "--profile", "y4", "--work", "w"], "/", "/h")).toThrow("not a commit name");
    expect(() => parseArgs(["--commit", "HEAD", "--work", "w"], "/", "/h")).toThrow("--profile is required");
    expect(() => parseArgs(["--commit", "HEAD", "--profile", "y4"], "/", "/h")).toThrow("--work is required");
  });
});

describe("proc parsing", () => {
  it("reads memory from smaps_rollup and counts swapped memory as used", () => {
    const text = "55a0-7ffd ---p 00000000 00:00 0 [rollup]\nRss:  204800 kB\nPss:  150321 kB\nPss_Dirty: 5 kB\nPss_Anon: 90000 kB\nPss_File:  60000 kB\nPss_Shmem:   321 kB\nSwap:  900 kB\nSwapPss:  700 kB\n";
    expect(parseSmapsRollup(text)).toEqual({ used: 151021, anonymous: 90000, file: 60000, shared: 321, swapped: 700 });
    expect(parseSmapsRollup(text.replace("SwapPss", "Other"))).toBeNull();
    expect(parseSmapsRollup("Rss: 1 kB\n")).toBeNull();
  });

  it("reads stat fields after a command name holding spaces and parentheses", () => {
    const fields = ["S", "41", ...Array.from({ length: 9 }, () => "0"), "250", "75", ...Array.from({ length: 6 }, () => "0"), "98765", "0"];
    const stat = parseProcStat(`1234 (Web (Content) x) ${fields.join(" ")}`);
    expect(stat).toEqual({ comm: "Web (Content) x", ppid: 41, utimeTicks: 250, stimeTicks: 75, startTicks: 98765 });
    expect(parseProcStat("1234 (short) S 1")).toBeNull();
    expect(parseProcStat("garbage")).toBeNull();
  });

  it("reads voluntary switches and defaults to zero", () => {
    expect(parseVoluntarySwitches("voluntary_ctxt_switches:\t812\nnonvoluntary_ctxt_switches:\t9\n")).toBe(812);
    expect(parseVoluntarySwitches("State: S\n")).toBe(0);
  });

  it("classifies processes by executable, then by the truncated command name", () => {
    expect(classifyProcess("ganbaru", "/t/release/ganbaru", "/t/release/ganbaru")).toBe("main");
    expect(classifyProcess("WebKitWebProces", "/usr/lib/x86_64-linux-gnu/webkit2gtk-4.1/WebKitWebProcess", "/b")).toBe("web");
    expect(classifyProcess("WebKitNetworkPr", null, "/b")).toBe("network");
    expect(classifyProcess("bwrap", "/usr/bin/bwrap", "/b")).toBe("other");
  });

  it("sums every part of memory per kind and in total", () => {
    const memory = (scale) => ({ used: 10 * scale, anonymous: 5 * scale, file: 2 * scale, shared: scale, swapped: 2 * scale });
    expect(sumMemory([
      { kind: "main", memory: memory(1) },
      { kind: "web", memory: memory(2) },
      { kind: "web", memory: memory(3) },
      { kind: "other", memory: memory(4) },
    ])).toEqual({ main: memory(1), web: memory(5), network: memory(0), other: memory(4), total: memory(10) });
  });
});

describe("slope", () => {
  it("is the change per step, however noisy the ends are", () => {
    expect(slope([5, 7, 9, 11])).toBe(2);
    expect(slope([4, 4, 4])).toBe(0);
    expect(slope([0, 10, 0, 10, 0])).toBe(0);
    expect(slope([3])).toBeNull();
  });
});

/** A WAL header with the given page size and salts. */
function walHeader(pageSize, salt1, salt2, magic = 0x377f0682) {
  const bytes = new Uint8Array(32);
  const view = new DataView(bytes.buffer);
  view.setUint32(0, magic);
  view.setUint32(4, 3007000);
  view.setUint32(8, pageSize);
  view.setUint32(12, 7);
  view.setUint32(16, salt1);
  view.setUint32(20, salt2);
  return bytes;
}

describe("WAL accounting", () => {
  it("parses both magic numbers and the 64 KiB page encoding", () => {
    expect(parseWalHeader(walHeader(4096, 1, 2))).toEqual({ pageSize: 4096, checkpointSeq: 7, salt1: 1, salt2: 2 });
    expect(parseWalHeader(walHeader(1, 1, 2, 0x377f0683))?.pageSize).toBe(65536);
  });

  it("refuses short headers, other magic numbers, and invalid page sizes", () => {
    expect(parseWalHeader(new Uint8Array(16))).toBeNull();
    expect(parseWalHeader(walHeader(4096, 1, 2, 0xdeadbeef))).toBeNull();
    expect(parseWalHeader(walHeader(3000, 1, 2))).toBeNull();
    expect(parseWalHeader(walHeader(256, 1, 2))).toBeNull();
  });

  it("matches frames by the generation's salts", () => {
    const frame = new Uint8Array(24);
    const view = new DataView(frame.buffer);
    view.setUint32(8, 11);
    view.setUint32(12, 22);
    expect(walFrameMatches(frame, { salt1: 11, salt2: 22 })).toBe(true);
    expect(walFrameMatches(frame, { salt1: 11, salt2: 23 })).toBe(false);
    expect(walFrameMatches(frame.subarray(0, 12), { salt1: 11, salt2: 22 })).toBe(false);
  });

  it("counts appended frames, whole new generations, and nothing on the first sight", () => {
    const frameBytes = 4096 + 24;
    expect(walBytesWritten(null, { generation: "a", frames: 9, frameBytes })).toBe(0);
    expect(walBytesWritten({ generation: "a", frames: 3, frameBytes }, { generation: "a", frames: 5, frameBytes })).toBe(2 * frameBytes);
    expect(walBytesWritten({ generation: "a", frames: 5, frameBytes }, { generation: "a", frames: 5, frameBytes })).toBe(0);
    expect(walBytesWritten({ generation: "a", frames: 9, frameBytes }, { generation: "b", frames: 2, frameBytes })).toBe(2 * frameBytes);
  });
});

describe("summarizeNetworkCalls", () => {
  it("allows loopback and unix sockets inside the run root and reports everything else", () => {
    const root = "/tmp/runs/current-1";
    const log = [
      `101 connect(5, {sa_family=AF_UNIX, sun_path="${root}/run/bus"}, 110) = 0`,
      `101 connect(6, {sa_family=AF_UNIX, sun_path="/run/user/1000/bus"}, 110) = 0`,
      `101 connect(6, {sa_family=AF_UNIX, sun_path="${root}-other/run/bus"}, 110) = 0`,
      `101 connect(6, {sa_family=AF_UNIX, sun_path=@"/tmp/.X11-unix/X0"}, 20) = 0`,
      `101 connect(6, {sa_family=AF_UNIX, sun_path=@"${root}/run/broadway48.socket"}, 83) = 0`,
      `105 bind(4, {sa_family=AF_UNIX, sun_path=@"6fa7f874f3d86fa0/bus/systemd-run/"}, 36) = 0`,
      "102 connect(7, {sa_family=AF_INET, sin_port=htons(8081), sin_addr=inet_addr(\"127.0.0.1\")}, 16) = 0",
      "102 connect(7, {sa_family=AF_INET, sin_port=htons(443), sin_addr=inet_addr(\"140.82.112.3\")}, 16) = -1 EINPROGRESS",
      "102 connect(8, {sa_family=AF_INET6, sin6_port=htons(80), sin6_flowinfo=htonl(0), inet_pton(AF_INET6, \"::1\", &sin6_addr), sin6_scope_id=0}, 28) = 0",
      "103 bind(4, {sa_family=AF_NETLINK, nl_pid=0, nl_groups=00000000}, 12) = 0",
      "103 sendmsg(4, {msg_name=NULL, msg_namelen=0}, 0) = 20",
      "104 +++ exited with 0 +++",
    ].join("\n");
    const summary = summarizeNetworkCalls(log, root, heldPort);
    expect(summary.checked).toBe(10);
    expect(summary.outside).toHaveLength(4);
    expect(summary.outside.join("\n")).toContain("/run/user/1000/bus");
    expect(summary.outside.join("\n")).toContain("-other/run/bus");
    expect(summary.outside.join("\n")).toContain("@\"/tmp/.X11-unix/X0\"");
    expect(summary.outside.join("\n")).toContain("140.82.112.3");
  });

  it("allows the socket of the display only to a run that draws on it", () => {
    const log = "10 connect(3, {sa_family=AF_UNIX, sun_path=@\"/tmp/.X11-unix/X7\"}, 110) = 0\n10 connect(3, {sa_family=AF_UNIX, sun_path=\"/tmp/.X11-unix/X0\"}, 110) = 0";
    expect(summarizeNetworkCalls(log, "/r", heldPort).outside).toHaveLength(2);
    const { outside } = summarizeNetworkCalls(log, "/r", heldPort, ["/tmp/.X11-unix/X7"]);
    expect(outside).toHaveLength(1);
    expect(outside[0]).toContain("X0");
  });

  it("allows exactly the two local name services by path, in traces with timestamps too", () => {
    const summary = summarizeNetworkCalls(
      [
        ...ALLOWED_SYSTEM_SOCKETS.map((path) => `10 1790000000.000001 connect(3, {sa_family=AF_UNIX, sun_path="${path}"}, 110) = 0`),
        `10 1790000000.000002 connect(3, {sa_family=AF_UNIX, sun_path=@"${ALLOWED_SYSTEM_SOCKETS[0]}"}, 110) = 0`,
        "10 1790000000.000003 connect(3, {sa_family=AF_UNIX, sun_path=\"/run/systemd/userdb/io.systemd.Machine\"}, 110) = 0",
        "10 1790000000.000004 bind(4, {sa_family=AF_INET, sin_port=htons(43821), sin_addr=inet_addr(\"0.0.0.0\")}, 16) = 0",
        "10 1790000000.000005 bind(4, {sa_family=AF_INET6, sin6_port=htons(43821), sin6_flowinfo=htonl(0), inet_pton(AF_INET6, \"::\", &sin6_addr), sin6_scope_id=0}, 28) = 0",
        "10 1790000000.000006 bind(4, {sa_family=AF_INET, sin_port=htons(8080), sin_addr=inet_addr(\"127.0.0.1\")}, 16) = 0",
      ].join("\n"),
      "/r",
      heldPort,
    );
    expect(summary.checked).toBe(7);
    expect(summary.outside).toHaveLength(4);
  });

  it("reports every socket of the person's own session, however its path is written", () => {
    const root = "/tmp/runs/current-1";
    const paths = ["/run/user/1000/bus", "/run/user/1000/keyring/control", "/var/run/dbus/system_bus_socket", "/run/dbus/system_bus_socket", `${root}/../../../run/user/1000/bus`];
    const summary = summarizeNetworkCalls(
      [
        ...paths.flatMap((path) => [
          `10 connect(3, {sa_family=AF_UNIX, sun_path="${path}"}, 110) = 0`,
          `10 sendmsg(3, {msg_name={sa_family=AF_UNIX, sun_path="${path}"}, msg_namelen=30}, 0) = 1`,
        ]),
        `10 connect(3, {sa_family=AF_UNIX, sun_path=@"/run/user/1000/at-spi/bus_0"}, 110) = 0`,
        `10 connect(3, {sa_family=AF_UNIX, sun_path="${root}/run/keyring/control"}, 110) = 0`,
      ].join("\n"),
      root,
      heldPort,
    );
    expect(summary.outside).toHaveLength(paths.length * 2 + 1);
    expect(summary.outside.join("\n")).not.toContain("current-1/run/keyring");
  });

  it("allows only refused attempts to bind the held port, whenever the answer arrives", () => {
    const attempt = (thread, port = heldPort) => `${thread} 1790000000.000001 bind(4, {sa_family=AF_INET, sin_port=htons(${port}), sin_addr=inet_addr("0.0.0.0")}, 16`;
    const refusal = ") = -1 EADDRINUSE (Address already in use)";
    const summary = summarizeNetworkCalls(
      [
        `${attempt(1)}${refusal}`,
        `${attempt(2)} <unfinished ...>`,
        `${attempt(3)} <unfinished ...>`,
        `${attempt(4)} <unfinished ...>`,
        `2 1790000000.000002 <... bind resumed>${refusal}`,
        "3 1790000000.000002 <... bind resumed>) = 0",
        `${attempt(5)}) = 0`,
        `${attempt(6, heldPort + 1)}${refusal}`,
      ].join("\n"),
      "/r",
      heldPort,
    );
    expect(summary.refused).toBe(2);
    expect(summary.outside.map((line) => line[0])).toEqual(["3", "5", "6", "4"]);
  });

  it("reports a listen on a socket its thread did not bind", () => {
    const summary = summarizeNetworkCalls(
      [
        "1 bind(4, {sa_family=AF_INET, sin_port=htons(0), sin_addr=inet_addr(\"127.0.0.1\")}, 16) = 0",
        "1 listen(4, 128) = 0",
        "1 listen(4, 128) = 0",
        "2 listen(5, 128) = 0",
        `3 bind(6, {sa_family=AF_INET, sin_port=htons(${heldPort}), sin_addr=inet_addr("0.0.0.0")}, 16) = -1 EADDRINUSE (Address already in use)`,
        "3 listen(6, 128) = 0",
      ].join("\n"),
      "/r",
      heldPort,
    );
    expect(summary.outside).toEqual(["1 listen(4, 128) = 0", "2 listen(5, 128) = 0", "3 listen(6, 128) = 0"]);
  });

  it("reports multicast sends", () => {
    const summary = summarizeNetworkCalls(
      "1 sendto(9, \"x\", 1, 0, {sa_family=AF_INET, sin_port=htons(5353), sin_addr=inet_addr(\"224.0.0.251\")}, 16) = 1",
      "/r",
      heldPort,
    );
    expect(summary.outside).toHaveLength(1);
  });

  it("reports connections a listener accepted from outside loopback and skips empty and unix accepts", () => {
    const summary = summarizeNetworkCalls(
      [
        "7 accept4(44, {sa_family=AF_INET, sin_port=htons(50000), sin_addr=inet_addr(\"192.168.1.40\")}, [16], SOCK_CLOEXEC) = 9",
        "7 accept4(44, {sa_family=AF_INET, sin_port=htons(50001), sin_addr=inet_addr(\"127.0.0.1\")}, [16], SOCK_CLOEXEC) = 10",
        "7 accept4(44, 0x7ffd, [16], SOCK_CLOEXEC) = -1 EAGAIN (Resource temporarily unavailable)",
        "7 accept4(12, {sa_family=AF_UNIX, sun_path=@\"8d5106da94fff\"}, [16 => 40], SOCK_CLOEXEC) = 13",
        "8 accept4(44,  <unfinished ...>",
        "8 <... accept4 resumed>{sa_family=AF_INET6, sin6_port=htons(50002), sin6_flowinfo=htonl(0), inet_pton(AF_INET6, \"fe80::2\", &sin6_addr), sin6_scope_id=2}, [28], SOCK_CLOEXEC) = 11",
      ].join("\n"),
      "/r",
      heldPort,
    );
    expect(summary.checked).toBe(4);
    expect(summary.outside).toEqual([
      expect.stringContaining("192.168.1.40"),
      expect.stringContaining("fe80::2"),
    ]);
  });

  it("reports batched sends to an outside address", () => {
    const summary = summarizeNetworkCalls(
      "9 sendmmsg(5, [{msg_hdr={msg_name={sa_family=AF_INET, sin_port=htons(53), sin_addr=inet_addr(\"8.8.8.8\")}, msg_namelen=16}}], 1, 0) = 1",
      "/r",
      heldPort,
    );
    expect(summary.outside).toHaveLength(1);
  });
});

describe("tailLines", () => {
  it("keeps the last non-empty lines in order", () => {
    expect(tailLines("a\n\nb\nc\n\n", 2)).toBe("b\nc");
  });

  it("returns every line when there are fewer than asked for, and nothing for an empty log", () => {
    expect(tailLines("only\n", 5)).toBe("only");
    expect(tailLines("", 5)).toBe("");
  });
});

describe("groupNetworkCalls", () => {
  it("counts calls that differ only by process and descriptor, keeping first appearance order", () => {
    const probe = "connect(36, {sa_family=AF_INET, sin_port=htons(9), sin_addr=inet_addr(\"192.0.2.1\")}, 16) = 0";
    const groups = groupNetworkCalls([
      `658669 ${probe}`,
      "658710 bind(44, {sa_family=AF_INET, sin_port=htons(43821), sin_addr=inet_addr(\"0.0.0.0\")}, 16) = 0",
      `658710 ${probe.replace("(36,", "(47,")}`,
      `658669 ${probe}`,
    ]);
    expect(groups).toEqual([
      { call: probe.replace("(36,", "(fd,"), count: 3, firstEpochMs: null },
      { call: "bind(fd, {sa_family=AF_INET, sin_port=htons(43821), sin_addr=inet_addr(\"0.0.0.0\")}, 16) = 0", count: 1, firstEpochMs: null },
    ]);
  });

  it("keeps the time of the first call", () => {
    expect(groupNetworkCalls(["7 1790000000.250000 connect(3, x) = 0", "8 1790000001.500000 connect(4, x) = 0"])).toEqual([
      { call: "connect(fd, x) = 0", count: 2, firstEpochMs: 1790000000250 },
    ]);
  });

  it("returns nothing for no lines", () => {
    expect(groupNetworkCalls([])).toEqual([]);
  });
});

describe("tourStepAt", () => {
  const steps = [
    { step: "view notes", startedAtEpochMs: 1000, elementsBefore: 1, elementsOpen: 2 },
    { step: "settings contacts", startedAtEpochMs: 2000, elementsBefore: 1, elementsOpen: 2 },
  ];

  it("names the step running at a time", () => {
    expect(tourStepAt(steps, 999)).toBe("before the tour");
    expect(tourStepAt(steps, 1999)).toBe("in view notes");
    expect(tourStepAt(steps, 2000)).toBe("in or after the last step, settings contacts");
  });

  it("says so when the trace or the tour cannot tell", () => {
    expect(tourStepAt(steps, null)).toBe("at an unknown step");
    expect(tourStepAt([], 1000)).toBe("at an unknown step");
  });
});

describe("identityViewProblem", () => {
  const step = (name, loadedItems) => ({ step: name, startedAtEpochMs: 1, elementsBefore: 1, elementsOpen: 2, ...(loadedItems === undefined ? {} : { loadedItems }) });

  it("accepts loaded views, which may hold nothing only in an empty vault", () => {
    expect(identityViewProblem([step("view notes", 9), step("view chat", 3)], "y1", [])).toBeNull();
    expect(identityViewProblem([step("view notes", 0), step("view chat", 0)], "empty", [])).toBeNull();
    expect(identityViewProblem([step("view notes", 9), step("view chat", 0)], "y1", [])).toContain("view chat loaded nothing");
  });

  it("refuses a tour that skipped a view or did not report its state", () => {
    expect(identityViewProblem([step("view notes", 9)], "empty", [])).toContain("view chat did not report");
    expect(identityViewProblem([step("view notes"), step("view chat", 1)], "empty", [])).toContain("view notes did not report");
  });

  it("still asks for the other view when one is allowed to fail", () => {
    expect(identityViewProblem([step("view notes", 9), step("view chat")], "y4", ["chat"])).toBeNull();
    expect(identityViewProblem([step("view notes"), step("view chat")], "y4", ["chat"])).toContain("view notes did not report");
  });
});

describe("coordinatorPort", () => {
  it("reads the installed app's port from the Rust constant and not the development one", () => {
    expect(coordinatorPort("pub const DEVELOPMENT_COORDINATOR_PORT: u16 = 2;\npub const COORDINATOR_PORT: u16 = 12_345;\n")).toBe(12_345);
    expect(heldPort).toBeGreaterThan(1024);
    expect(() => coordinatorPort("pub const PORT: u16 = 1;")).toThrow("declares no COORDINATOR_PORT");
  });
});

describe("holdPort", () => {
  const attempt = (port, host) => new Promise((resolve) => {
    const server = createServer();
    server.once("error", (error) => resolve(error.code));
    server.listen({ port, host }, () => server.close(() => resolve("listening")));
  });

  it("keeps the port from a listener on every address until it is released", async () => {
    const held = await holdPort(0);
    const { port } = held.address();
    try {
      expect(await attempt(port, "0.0.0.0")).toBe("EADDRINUSE");
      await expect(holdPort(port)).rejects.toThrow(`port ${port}, which Ganbaru serves LAN sync on, is already in use`);
    } finally {
      await new Promise((resolve) => held.close(resolve));
    }
    expect(await attempt(port, "0.0.0.0")).toBe("listening");
  });

  it("drops whoever connects", async () => {
    const held = await holdPort(0);
    const socket = createConnection({ port: held.address().port, host: "127.0.0.1" });
    socket.on("error", () => {});
    await new Promise((resolve) => socket.once("close", resolve));
    expect(socket.bytesRead).toBe(0);
    await new Promise((resolve) => held.close(resolve));
  });
});

describe("KEYRING_LAUNCHER", () => {
  it("serves only secrets and never puts the password in an argument or the environment", () => {
    expect(KEYRING_LAUNCHER).toContain("--components=secrets");
    expect(KEYRING_LAUNCHER).toContain("--control-directory=\"$control\"");
    expect(KEYRING_LAUNCHER).not.toContain("export");
  });
});

describe("openingProblem", () => {
  const limits = { launchTimeoutSeconds: 10, tourTimeoutMinutes: 1, allowFailedViews: ["chat"], display: "broadway" };
  const launched = { phases: [{ phase: "launched", detail: { viewport: { width: 1920, height: 1080, devicePixelRatio: 1 } } }] };

  it("refuses a page in any other window", () => {
    expect(openingProblem({ phases: [{ phase: "launched", detail: {} }] }, false, 0, limits)).toContain("undefined by undefined");
  });

  it("limits the launch until the first phase, and the tour after it", () => {
    expect(openingProblem(null, false, 10_000, limits)).toBeNull();
    expect(openingProblem(null, false, 10_001, limits)).toBe("usable paint was not reached within 10 s");
    expect(openingProblem(launched, false, 60_000, limits)).toBeNull();
    expect(openingProblem(launched, false, 60_001, limits)).toBe("the tour did not finish within 1 min");
  });

  it("names the failure the driver reported, and an app that exited", () => {
    const failed = { phases: [...launched.phases, { phase: "failed", detail: { message: "Calendar view is not mounted" } }] };
    expect(openingProblem(failed, true, 0, limits)).toBe("Calendar view is not mounted");
    expect(openingProblem(launched, true, 0, limits)).toBe("the app exited");
  });

  it("refuses a view's error unless the view is allowed to fail", () => {
    const withErrors = { ...launched, viewErrors: [{ view: "chat", error: "kept loading" }] };
    expect(openingProblem(withErrors, false, 0, limits)).toBeNull();
    expect(openingProblem(withErrors, false, 0, { ...limits, allowFailedViews: ["notes"] })).toBe("view chat shows an error: kept loading");
  });
});

describe("storedBuildProblem", () => {
  const manifest = { commit: "a".repeat(40), identifier: "org.example.app", binary: "app", sha256: "f00d", builtAt: "2026-01-01T00:00:00.000Z" };

  it("accepts a build whose commit and digest match", () => {
    expect(storedBuildProblem(manifest, manifest.commit, "f00d")).toBeNull();
  });

  it("refuses another commit, a changed binary, and an incomplete manifest", () => {
    expect(storedBuildProblem(manifest, "b".repeat(40), "f00d")).toContain("names commit");
    expect(storedBuildProblem(manifest, manifest.commit, "beef")).toContain("SHA-256");
    expect(storedBuildProblem({ ...manifest, builtAt: undefined }, manifest.commit, "f00d")).toContain("no builtAt");
    expect(storedBuildProblem(null, manifest.commit, "f00d")).toContain("not an object");
  });
});

describe("spread", () => {
  it("takes the median of odd and even counts and ignores non-finite values", () => {
    expect(spread([5, 1, 3])).toEqual({ median: 3, min: 1, max: 5, count: 3 });
    expect(spread([4, 1, 3, 2])).toEqual({ median: 2.5, min: 1, max: 4, count: 4 });
    expect(spread([Number.NaN, 2])).toEqual({ median: 2, min: 2, max: 2, count: 1 });
    expect(spread([])).toBeNull();
  });

  it("formats the range only when repeats differ", () => {
    expect(formatSpread([10.04, 12.5, 11], 1)).toBe("11.0 (10.0 to 12.5)");
    expect(formatSpread([7, 7], 0)).toBe("7");
    expect(formatSpread([3], 2)).toBe("3.00");
    expect(formatSpread([], 1)).toBe("n/a");
  });
});

/** A memory sample with `kb` used by the main process and `extraKb` more in the total alone. */
function memorySample(kb, extraKb = 0) {
  const split = (used) => ({ used, anonymous: used / 2, file: used / 4, shared: 0, swapped: used / 4 });
  return { main: split(kb), web: split(kb * 2), network: split(kb / 4), other: split(0), total: split(kb * 3.25 + extraKb) };
}

/** A complete run with `kb` used by the main process in every sample. */
function run(kb, overrides = {}) {
  const sample = memorySample(kb);
  return {
    launchMs: 900,
    weekDrawnMs: 700,
    excludedViews: [],
    memory: { launched: sample, "calendar-before": sample, "calendar-after": memorySample(kb, 2048), projects: sample, toured: sample, idle: memorySample(kb, 1024) },
    visited: { projects: 15 },
    cpuSeconds: 0.5,
    voluntarySwitches: 1200,
    walBytes: 0,
    tourSteps: 24,
    unchangedSteps: [],
    viewErrors: [],
    weekSteps: 60,
    loadBefore: 0.25,
    otherCpuLaunch: 0.5,
    otherCpuRun: 3,
    failure: null,
    ...overrides,
  };
}

describe("viewportProblem", () => {
  it("accepts only the whole screen at scale 1", () => {
    expect(viewportProblem({ width: 1920, height: 1080, devicePixelRatio: 1 })).toBeNull();
    expect(viewportProblem({ width: 360, height: 760, devicePixelRatio: 1 }, { width: 360, height: 760 })).toBeNull();
    expect(viewportProblem({ width: -98304, height: -73728, devicePixelRatio: -1 / 96 })).toContain("-98304 by -73728");
    expect(viewportProblem({ width: 1920, height: 1080, devicePixelRatio: 2 })).toContain("scale 2");
    expect(viewportProblem({ width: 1024, height: 768, devicePixelRatio: 1 })).toContain("1024 by 768");
  });

  it("refuses a page that reports no window", () => {
    expect(viewportProblem(undefined)).toContain("undefined");
  });

  it("accepts any real window of a session, and no broken one", () => {
    expect(viewportProblem({ width: 1440, height: 870, devicePixelRatio: 1.25 }, null)).toBeNull();
    expect(viewportProblem({ width: 0, height: 870, devicePixelRatio: 1 }, null)).toContain("no window");
    expect(viewportProblem(undefined, null)).toContain("no window");
  });
});

describe("screenSizeFrame", () => {
  it("is one masked binary frame holding the event code and the size", () => {
    const frame = screenSizeFrame({ width: 1920, height: 1080 });
    expect([...frame.subarray(0, 6)]).toEqual([0x82, 0x80 | 20, 0, 0, 0, 0]);
    expect([6, 10, 14, 18, 22].map((offset) => frame.readInt32BE(offset))).toEqual([100, 0, 0, 1920, 1080]);
  });
});

describe("displays", () => {
  it("leads the app to exactly one display", () => {
    expect(xvfbEnv(7, "/w/m.so")).toEqual({ GDK_BACKEND: "x11", DISPLAY: ":7", GTK_MODULES: "/w/m.so" });
    expect(broadwayEnv(41, "/w/m.so")).toEqual({ GDK_BACKEND: "broadway", BROADWAY_DISPLAY: ":41", GTK_MODULES: "/w/m.so" });
  });

  it("waits for the whole line with the number of an X11 display", () => {
    expect(parseDisplayNumber("")).toBeNull();
    expect(parseDisplayNumber("1")).toBeNull();
    expect(parseDisplayNumber("12\n")).toBe(12);
  });

  it("names the session display by an absolute path, without a module", () => {
    const expected = { kind: "session", env: { GDK_BACKEND: "wayland", WAYLAND_DISPLAY: "/run/u/wayland-1" }, server: null, sockets: ["/run/u/wayland-1"] };
    expect(sessionDisplay({ WAYLAND_DISPLAY: "wayland-1", XDG_RUNTIME_DIR: "/run/u" })).toEqual(expected);
    expect(sessionDisplay({ WAYLAND_DISPLAY: "/run/u/wayland-1" })).toEqual(expected);
    expect(() => sessionDisplay({ XDG_RUNTIME_DIR: "/run/u" })).toThrow("WAYLAND_DISPLAY");
    expect(() => sessionDisplay({ WAYLAND_DISPLAY: "wayland-1" })).toThrow("XDG_RUNTIME_DIR");
  });
});

describe("apps", () => {
  it("runs the GPUI app only as an existing binary on a display it can draw on", () => {
    const gpui = ["--work", "/w", "--profile", "y4", "--app", "gpui", "--binary", "/b"];
    expect(parseArgs([...gpui, "--display", "xvfb"], "/", "/h")).toMatchObject({ app: "gpui", display: "xvfb" });
    expect(() => parseArgs(gpui, "/", "/h")).toThrow("Broadway");
    expect(() => parseArgs(["--work", "/w", "--app", "gpui", "--commit", "HEAD", "--display", "xvfb"], "/", "/h")).toThrow("--binary");
    expect(() => parseArgs([...required, "--app", "other"], "/", "/h")).toThrow("unknown app other");
    expect(() => parseArgs([...required, "--display", "other"], "/", "/h")).toThrow("unknown display other");
    expect(parseArgs(required, "/", "/h")).toMatchObject({ app: "tauri", display: "broadway" });
  });

  it("gives the GPUI app its vault by argument and names its config folder", () => {
    const folders = runFolders("/w/runs/current-1");
    expect(APPS.gpui.args(folders)).toEqual(["--vault", folders.vault]);
    expect(APPS.tauri.args(folders)).toEqual([]);
    const platform = readFileSync(path.join(repoRoot, "apps/desktop/app/src/platform/mod.rs"), "utf8");
    expect(platform).toContain(`APP_IDENTIFIER: &str = "${GPUI_IDENTIFIER}"`);
  });

  it("reads the main views an app leaves out from its exclusions", () => {
    expect(excludedViews([{ surface: "view notes", reason: "a" }, { surface: "title bar panels", reason: "b" }])).toEqual(["notes"]);
    expect(excludedViews(undefined)).toEqual([]);
  });
});

describe("graphics memory", () => {
  const client = (id, device = "0000:04:00.0") =>
    `pos:\t0\ndrm-driver:\tamdgpu\ndrm-client-id:\t${id}\ndrm-pdev:\t${device}\ndrm-memory-vram:\t2048 KiB\ndrm-memory-gtt: \t1 MiB\ndrm-memory-cpu: \t9 KiB\n`;

  it("adds the memory of a client and skips other descriptors", () => {
    expect(parseDrmClient(client(3))).toEqual({ client: "0000:04:00.0 3", kb: 3072 });
    expect(parseDrmClient("drm-client-id:\t4\ndrm-memory-gtt:\t4096\n")).toEqual({ client: " 4", kb: 4 });
    expect(parseDrmClient("pos:\t0\nflags:\t02\n")).toBeNull();
  });

  it("counts a client once for all its descriptors, and one id on two devices twice", () => {
    const clients = [client(3), client(3), client(3, "0000:05:00.0")].map(parseDrmClient);
    expect(sumGraphicsMemory(clients)).toBe(6144);
    expect(sumGraphicsMemory([])).toBe(0);
  });
});

describe("processStartEpochMs", () => {
  it("places the start of this process before now", () => {
    const age = Date.now() - processStartEpochMs(process.pid, clockTicksPerSecond());
    expect(Math.abs(age - process.uptime() * 1000)).toBeLessThan(2000);
    expect(() => processStartEpochMs(0, 100)).toThrow("process 0");
  });
});

describe("parseBusyTicks", () => {
  it("adds the busy fields of the whole machine and leaves idle, disk wait, and guest time out", () => {
    expect(parseBusyTicks("cpu  100 20 30 4000 500 6 7 8 90 10\ncpu0 1 2 3 4 5 6 7 8 9 10\n")).toBe(171);
    expect(parseBusyTicks("")).toBeNaN();
  });
});

const noFailedLaunch = { started: 3, failures: [] };

describe("partialReason", () => {
  it("is null for full runs, and names failed views once and runs that stopped early", () => {
    expect(partialReason([run(1), run(1)])).toBeNull();
    const views = run(1, { viewErrors: [{ view: "chat", error: "a" }, { view: "chat", error: "b" }, { view: "calendar", error: "c" }] });
    expect(partialReason([run(1), views])).toBe("PARTIAL: chat, calendar failed");
    expect(partialReason([run(1, { failure: "the app exited" }), views])).toBe("PARTIAL: chat, calendar failed; 1 of 2 runs stopped early");
    expect(partialReason([run(1, { excludedViews: ["notes"] })])).toBe("PARTIAL: no notes");
  });
});

describe("retryLaunch", () => {
  const launches = () => ({ started: 0, failures: [] });

  it("retries failed launches, counts each, and returns the first that worked", async () => {
    const tally = launches();
    const result = await retryLaunch(tally, "repeat 1", async (attempt) => {
      if (attempt < 3) throw new LaunchFailure("no usable paint");
      return attempt;
    });
    expect(result).toBe(3);
    expect(tally).toEqual({ started: 3, failures: ["repeat 1, launch 1: no usable paint", "repeat 1, launch 2: no usable paint"] });
  });

  it("gives up with null after the bound, and passes any other error through", async () => {
    const tally = launches();
    expect(await retryLaunch(tally, "first open", async () => { throw new LaunchFailure("x"); })).toBeNull();
    expect(tally.failures).toHaveLength(3);
    await expect(retryLaunch(launches(), "first open", async () => { throw new Error("broken seed"); })).rejects.toThrow("broken seed");
  });
});

describe("renderTable", () => {
  const options = parseArgs([...required, "--idle-minutes", "2", "--cpu-minutes", "1"], "/", "/h");

  it("prints one column per build with every metric row", () => {
    const table = renderTable(options, "y4", [
      { label: "baseline abc1234", runs: [run(102400), run(112640)], launches: noFailedLaunch },
      { label: "current", runs: [run(102400)], launches: noFailedLaunch },
    ]);
    const lines = table.split("\n");
    expect(lines[2]).toBe("| Metric | baseline abc1234 (2 runs) | current (1 runs) |");
    expect(table).toContain("| Launch to usable paint (ms) | 900 | 900 |");
    expect(table).toContain("| Memory after launch, main process (MB) | 105.0 (100.0 to 110.0) | 100.0 |");
    expect(table).toContain("| Memory after 2 idle min, all processes (MB) | ");
    expect(table).toContain("| Calendar memory kept after 60 held week steps, all processes (MB) | 2.0 | 2.0 |");
    expect(table).toContain("| Memory growth from launch to after 2 idle min, all processes (MB) | 1.0 | 1.0 |");
    expect(table).toContain("| CPU over 1 idle min (s) | 0.50 | 0.50 |");
    expect(table).toContain("| WAL bytes written over 1 idle min (KB) | 0.0 | 0.0 |");
    expect(table).toContain("| CPU cores other processes used during launch | 0.50 | 0.50 |");
    expect(table).not.toContain("Failures:");
  });

  it("prints n/a for missing samples and lists failures and unchanged steps", () => {
    const failed = { ...run(0), launchMs: null, memory: {}, visited: {}, cpuSeconds: null, failure: "usable paint was not reported" };
    const shownError = run(1024, { unchangedSteps: ["panel Mod + Shift + M"], viewErrors: [{ view: "chat", error: "Chat could not be loaded." }] });
    const table = renderTable(options, "y4", [{ label: "current", runs: [failed, shownError], launches: noFailedLaunch }]);
    expect(table).toContain("| Metric | current (2 runs, PARTIAL: chat failed; 1 of 2 runs stopped early) |");
    expect(table).toContain("Views that showed an error instead of their data:\n- current repeat 2, chat: Chat could not be loaded.");
    expect(table).toContain("| Launch to usable paint (ms) | 900 |");
    expect(table).toContain("| Calendar memory kept after 60 held week steps, all processes (MB) | 2.0 |");
    expect(renderTable(options, "y4", [{ label: "current", runs: [failed], launches: noFailedLaunch }])).toContain("| CPU over 1 idle min (s) | n/a |");
    expect(table).toContain("- current repeat 1: usable paint was not reported");
    expect(table).toContain("- current repeat 2: panel Mod + Shift + M");
  });

  it("puts the failed launches beside the launch time, also when none succeeded", () => {
    const launches = { started: 4, failures: ["first open, launch 1: usable paint was not reached within 720 s"] };
    const table = renderTable(options, "y4", [{ label: "current", runs: [run(1)], launches }]);
    expect(table).toContain("| Launch to usable paint (ms) | 900, 1 of 4 launches FAILED |");
    expect(table).toContain("Launches that never reached usable paint:\n- current, first open, launch 1: usable paint was not reached within 720 s");
    expect(renderTable(options, "y4", [{ label: "current", runs: [], launches }])).toContain("| n/a, 1 of 4 launches FAILED |");
  });
});

describe("renderMemory", () => {
  /** A run whose main process ends round `n` at `mb[n - 1]`. */
  const roundsRun = (mb) => run(102400, { memory: Object.fromEntries(mb.map((value, index) => [`round ${index + 1}`, memorySample(value * 1024)])) });

  it("splits every checkpoint by process and names how many rows a visit opened", () => {
    const table = renderMemory("y4", { label: "current", runs: [run(102400), run(112640)] });
    expect(table).toContain("| launched | main | 105.0 (100.0 to 110.0) | 52.5 (50.0 to 55.0) | 26.3 (25.0 to 27.5) | 0.0 | 26.3 (25.0 to 27.5) |");
    expect(table).toContain("| 15 projects | web | ");
    expect(table).toContain("| idle | all | ");
    expect(table).not.toContain("| other |");
    expect(table).not.toContain("Added per round");
  });

  it("marks every memory column of a build whose runs did not load all views", () => {
    const partial = { ...roundsRun([100, 180, 200, 202]), viewErrors: [{ view: "chat", error: "timed out" }] };
    const table = renderMemory("y4", { label: "current", runs: [partial] });
    expect(table).toContain("| Checkpoint | Process | Used, PARTIAL | Anonymous, PARTIAL | File, PARTIAL | Shared, PARTIAL | Swapped, PARTIAL |");
    expect(table).toContain("| Process | Added per round, PARTIAL | Change between two rounds, PARTIAL |");
    expect(table).toContain("PARTIAL: chat failed.");
    expect(renderMemory("y4", { label: "current", runs: [run(1)] })).not.toContain("PARTIAL");
  });

  it("counts growth from round 3, so caches filled by the first two do not show as growth", () => {
    const table = renderMemory("y4", { label: "current", runs: [roundsRun([100, 180, 200, 202, 204]), roundsRun([100, 190, 200, 203, 206])] });
    expect(table).toContain("| main | 2.50 (2.00 to 3.00) | 2.50 (2.00 to 3.00) |");
    expect(table).toContain("| web | 5.00 (4.00 to 6.00) | ");
  });

  it("prints no growth below two counted rounds, or for a run that failed before them", () => {
    expect(renderMemory("y4", { label: "current", runs: [roundsRun([100, 180, 200])] })).not.toContain("Added per round");
    const table = renderMemory("y4", { label: "current", runs: [roundsRun([100]), roundsRun([100, 180, 200, 202])] });
    expect(table).toContain("| main | 2.00 | 2.00 |");
  });
});

describe("renderLaunchRatios", () => {
  const launches = { empty: noFailedLaunch, y4: noFailedLaunch };
  const build = { label: "current", launches, runs: { empty: [run(1), run(1), run(1)], y4: [run(1, { launchMs: 1200 }), run(1, { launchMs: 900 }), run(1, { launchMs: 1125 })] } };

  it("divides the medians of each seeded profile by the empty one", () => {
    expect(renderLaunchRatios([build], ["empty", "y4"])).toContain("| Launch to usable paint, `y4` over `empty` | 1.25 |");
  });

  it("prints nothing without both kinds of vault, and n/a when every launch of one failed", () => {
    expect(renderLaunchRatios([build], ["y4"])).toBeNull();
    expect(renderLaunchRatios([build], ["empty"])).toBeNull();
    const failedLaunch = { ...launches, y4: { started: 4, failures: ["repeat 1, launch 1: x"] } };
    expect(renderLaunchRatios([{ ...build, launches: failedLaunch }], ["empty", "y4"])).toContain("| 1.25, 1 of 4 launches FAILED |");
    const failed = { label: "current", launches, runs: { empty: [run(1, { launchMs: null })], y4: build.runs.y4 } };
    expect(renderLaunchRatios([failed], ["empty", "y4"])).toContain("| n/a |");
  });
});

describe("checkSocketPaths", () => {
  it("accepts the longest root whose sockets still fit and refuses one byte more", () => {
    const longest = `/${"w".repeat(107 - 20 - "/run".length - 1)}`;
    expect(() => checkSocketPaths(["/w", longest])).not.toThrow();
    expect(() => checkSocketPaths(["/w", `${longest}w`])).toThrow("--work is 1 bytes too long");
  });

  it("counts bytes, not characters", () => {
    expect(() => checkSocketPaths([`/${"é".repeat(60)}`])).toThrow("too long");
  });
});

describe("isolation", () => {
  const folders = runFolders("/w/runs/current-1");

  it("keeps every folder under the run root", () => {
    for (const folder of Object.values(folders)) expect(folder.startsWith("/w/runs/current-1")).toBe(true);
  });

  it("inherits nothing and points every location into the run root", () => {
    const display = { env: broadwayEnv(42, "/w/runs/current-1/desktop-module.so") };
    const env = isolatedEnv(folders, display, "token");
    expect(env.PATH).toBe("/usr/bin:/bin");
    expect(env.BROADWAY_DISPLAY).toBe(":42");
    expect(env[APP_RUN_ENV]).toBe("token");
    expect(env.DBUS_SESSION_BUS_ADDRESS).toBeUndefined();
    expect(env.DISPLAY).toBeUndefined();
    expect(env.WAYLAND_DISPLAY).toBeUndefined();
    for (const key of ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME", "XDG_RUNTIME_DIR"]) {
      expect(env[key].startsWith("/w/runs/current-1/")).toBe(true);
    }
    expect(isolatedEnv(folders, display, null)[APP_RUN_ENV]).toBeUndefined();
    expect(env.JSC_logGC).toBeUndefined();
    expect(isolatedEnv(folders, display, "token", true).JSC_logGC).toBe("1");
  });

  it("listens only inside the runtime folder and activates no services", () => {
    const config = sessionBusConfig(folders.runtime);
    expect(config).toContain(`<listen>unix:dir=${folders.runtime}</listen>`);
    expect(config).not.toContain("servicedir");
    expect(config).not.toContain("tcp:");
  });

  it("activates only the run's vault", () => {
    const state = appStateForVault({ deviceId: "d", activeVaultPath: "/old", recentVaultPaths: ["/old", "/older"], chat: {} }, "/w/v");
    expect(state).toEqual({ deviceId: "d", activeVaultPath: "/w/v", recentVaultPaths: ["/w/v"], chat: {} });
  });
});

describe("request and vault marker", () => {
  it("builds the request the native claim checks", () => {
    const options = parseArgs(required, "/", "/h");
    expect(appRunRequest("t".repeat(32), 1000, options)).toEqual({
      harnessVersion: APP_RUN_HARNESS_VERSION,
      token: "t".repeat(32),
      vaultId: MEASUREMENT_VAULT_ID,
      createdAtMs: 1000,
      plan: {
        tour: "full",
        sampleHoldMs: 3000, tourStepMs: 1500, calendarWeekSteps: 60, calendarSettleMs: 5000,
        visitedItems: 20, rounds: 1, roundSettleMs: 30_000,
      },
    });
  });

  it("asks for the tour the option names", () => {
    const options = parseArgs([...required, "--tour", "reduced"], "/", "/h");
    expect(appRunRequest("t".repeat(32), 1000, options).plan.tour).toBe("reduced");
    expect(() => parseArgs([...required, "--tour", "short"], "/", "/h")).toThrow("unknown tour short");
  });

  it("marks the empty vault as a measurement vault that never held data", () => {
    expect(emptyVaultMarker("2026-01-01T00:00:00Z")).toMatchObject({ app: VAULT_APP_MARKER, vaultId: MEASUREMENT_VAULT_ID, hasData: false });
  });

  it("lists tour steps whose open state matched the state before", () => {
    expect(unchangedTourSteps([
      { step: "view notes", elementsBefore: 10, elementsOpen: 50 },
      { step: "panel Mod + Shift + Q", elementsBefore: 50, elementsOpen: 50 },
      { step: "view chat" },
    ])).toEqual(["panel Mod + Shift + Q"]);
  });

  it("mirrors the native names", () => {
    const appRun = readFileSync(path.join(repoRoot, "crates/ganbaru-host/src/app_run.rs"), "utf8");
    expect(appRun).toContain(`APP_RUN_ENV: &str = "${APP_RUN_ENV}"`);
    expect(appRun).toContain(`APP_RUN_HARNESS_VERSION: u32 = ${APP_RUN_HARNESS_VERSION};`);
    expect(appRun).toContain(`MEASUREMENT_VAULT_ID: &str = "${MEASUREMENT_VAULT_ID}"`);
    expect(appRun).toContain(`REQUEST_FILE: &str = "${REQUEST_FILE}"`);
    expect(appRun).toContain(`REPORT_FILE: &str = "${REPORT_FILE}"`);
    const marker = readFileSync(path.join(repoRoot, "crates/ganbaru-sync-replica/src/backup/extract.rs"), "utf8");
    expect(marker).toContain(`VAULT_APP_MARKER: &str = "${VAULT_APP_MARKER}"`);
    expect(marker).toContain(`VAULT_SCHEMA_VERSION: u32 = ${VAULT_SCHEMA_VERSION};`);
  });

  it("names the sources a baseline needs as files that exist", () => {
    expect(APP_RUN_SOURCES.length).toBeGreaterThan(0);
    for (const source of APP_RUN_SOURCES) expect(existsSync(path.join(repoRoot, source))).toBe(true);
  });
});
