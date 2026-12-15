import { describe, expect, it } from "vitest";
import {
  buildReference, comparableSettings, FRAME_TOLERANCE, isBuiltFrontend, mergeReports, mergeScenarios, parseProbeArgs,
  renderScenarios, settingsMismatch, shellsOf, surfaceProblems, unstableLooking,
} from "./stability-probe.mjs";

const environment = { width: 1200, height: 800, devicePixelRatio: 1, probedFrames: 60, buildRef: "a" };

function measurement(overrides = {}) {
  return {
    elementsInFirstFrame: 10, elementsInLastFrame: 12, appeared: 2, movedOrResized: 1, disappeared: 0,
    settledFrame: 5, framesToShow: 3, probedMs: 1000, settled: true,
    appearedElements: [], movedElements: [], disappearedElements: [], ...overrides,
  };
}

function report(...surfaces) {
  return { environments: { desktop: environment }, rejectedCommands: {}, knownSurfaces: surfaces.map(({ id }) => id), surfaces };
}

function surface(id, overrides = {}) {
  return { id, stillBefore: true, measurement: measurement(overrides) };
}

function referenceOf(...reports) {
  return buildReference(mergeReports(reports), comparableSettings({ desktop: environment }, "y1", "seed"), "abc", reports.length);
}

describe("parseProbeArgs", () => {
  it("resolves paths and removes repeated surfaces", () => {
    const options = parseProbeArgs(["--", "run", "--work", "w", "--surface", "launch,view:notes:first,launch"], "/base");
    expect(options).toMatchObject({ command: "run", work: "/base/w", surfaces: ["launch", "view:notes:first"], runs: 1, compare: true });
  });

  it.each([
    [[]],
    [["run"]],
    [["run", "--work"]],
    [["run", "--work", "w", "--profile", "empty"]],
    [["run", "--work", "w", "--runs", "0"]],
    [["build", "--work", "w", "--runs", "2"]],
    [["run", "--work", "w", "--write-reference", "--surface", "launch"]],
    [["scenarios", "--work", "w", "--write-reference"]],
    [["scenarios", "--work", "w", "--surface", "launch"]],
  ])("refuses %j", (argv) => {
    expect(() => parseProbeArgs(argv, "/base")).toThrow();
  });
});

describe("mergeReports", () => {
  it("keeps the largest counts and the smallest final content", () => {
    const merged = mergeReports([
      report(surface("a", { appeared: 1, settledFrame: 9, elementsInLastFrame: 12 })),
      report(surface("a", { appeared: 4, settledFrame: 2, elementsInLastFrame: 11, appearedElements: [{ descriptor: "p", count: 4 }] })),
    ]);
    expect(merged.a.measurement).toMatchObject({
      appeared: 4, settledFrame: 9, elementsInLastFrame: 11, appearedElements: [{ descriptor: "p", count: 4 }],
    });
    expect(merged.a.problems).toEqual([]);
  });

  it("keeps a problem one launch had", () => {
    const merged = mergeReports([report(surface("a")), report({ id: "a", stillBefore: true, error: "did not open" })]);
    expect(merged.a.problems).toEqual(["did not open"]);
    expect(merged.a.measurement).not.toBeNull();
  });
});

describe("unstableLooking", () => {
  it("names surfaces that had a problem or changed late, and no others", () => {
    const merged = mergeReports([report(
      surface("still"), surface("late", { settledFrame: 58 }), surface("endless", { settled: false }), { id: "gone", stillBefore: true, error: "did not open" },
    )]);
    expect(unstableLooking(merged)).toEqual(["late", "endless", "gone"]);
  });
});

describe("buildReference", () => {
  it("lists a surface that never settled as unstable instead of giving it limits", () => {
    const reference = referenceOf(report(surface("b", { settled: false }), surface("a")));
    expect(Object.keys(reference.surfaces)).toEqual(["a"]);
    expect(reference.unstable).toEqual({ b: "still changing in the last probed frame" });
  });

  it("leaves a streaming surface out with its reason, however it measured", () => {
    const merged = mergeReports([report(surface("a"), surface("b"))]);
    const reference = buildReference(merged, comparableSettings({ desktop: environment }, "y1", "seed"), "abc", 1, { b: "replies arrive word by word" });
    expect(Object.keys(reference.surfaces)).toEqual(["a"]);
    expect(reference.unstable).toEqual({ b: "replies arrive word by word" });
  });
});

describe("surfaceProblems", () => {
  const reference = referenceOf(report(surface("a")));

  it("passes the same counts and lower ones", () => {
    expect(surfaceProblems("a", surface("a"), reference)).toEqual([]);
    expect(surfaceProblems("a", surface("a", { appeared: 0, settledFrame: 0 }), reference)).toEqual([]);
  });

  it.each(["appeared", "movedOrResized", "disappeared"])("fails one more in %s", (key) => {
    expect(surfaceProblems("a", surface("a", { [key]: measurement()[key] + 1 }), reference)).toHaveLength(1);
  });

  it("allows frame counts their tolerance and no more", () => {
    const at = (extra) => surfaceProblems("a", surface("a", { settledFrame: measurement().settledFrame + extra }), reference);
    expect(at(FRAME_TOLERANCE)).toEqual([]);
    expect(at(FRAME_TOLERANCE + 1)).toHaveLength(1);
  });

  it("fails when content is missing at the end, so late content cannot pass as stable", () => {
    expect(surfaceProblems("a", surface("a", { elementsInLastFrame: 11 }), reference)).toHaveLength(1);
  });

  it("fails a surface that was not probed, failed, or is unknown", () => {
    expect(surfaceProblems("a", undefined, reference)).toHaveLength(1);
    expect(surfaceProblems("a", { id: "a", stillBefore: true, error: "gone" }, reference)).toEqual(["gone"]);
    expect(surfaceProblems("new", surface("new"), reference)).toHaveLength(1);
  });
});

describe("shellsOf", () => {
  it("launches only the shells the surfaces belong to", () => {
    const names = (surfaces) => shellsOf(surfaces).map(({ name }) => name);
    expect(names(null)).toEqual(["desktop", "android"]);
    expect(names(["launch"])).toEqual(["desktop"]);
    expect(names(["mobile:launch"])).toEqual(["android"]);
  });
});

describe("settingsMismatch", () => {
  const settings = comparableSettings({ desktop: environment }, "y1", "seed");
  const reference = buildReference({}, comparableSettings({ desktop: environment, android: environment }, "y1", "seed"), "abc", 5);

  it("accepts a part of the shells and names what differs", () => {
    expect(settingsMismatch(settings, reference)).toBeNull();
    expect(settingsMismatch({ ...settings, profile: "y4" }, reference)).toContain("profile");
    expect(settingsMismatch({ ...settings, vault: "another" }, reference)).toContain("vault");
    expect(settingsMismatch({ ...settings, windows: { desktop: "10x10@1" } }, reference)).toContain("desktop window");
  });
});

describe("mergeScenarios", () => {
  const times = (medianMs, slowestMs, longestFrameMs) => ({ steps: 2, medianMs, slowestMs, longestFrameMs });

  it("takes the median of the launches and the worst step and frame of any", () => {
    const merged = mergeScenarios([
      { environment, scenarios: [{ id: "a", times: times(30, 40, 50) }] },
      { environment, scenarios: [{ id: "a", times: times(10, 90, 20) }] },
      { environment, scenarios: [{ id: "a", times: times(20, 30, 70) }] },
    ]);
    expect(merged.a).toEqual({ times: times(20, 90, 70), problems: [] });
  });

  it("keeps the problem of a scenario that timed nothing and shows it", () => {
    const merged = mergeScenarios([{ environment, scenarios: [{ id: "a", error: "no List" }] }]);
    expect(merged.a).toEqual({ times: null, problems: ["no List"] });
    expect(renderScenarios(merged)).toContain("no List");
  });
});

describe("isBuiltFrontend", () => {
  const manifest = { commit: "abcdef0123", dirty: true, sha256: "", binary: "" };

  it("accepts the built commit, clean or not, and refuses another or an unknown one", () => {
    const accepts = (buildRef) => isBuiltFrontend({ ...environment, buildRef }, manifest);
    expect(["0.1.0+abcdef0", "0.1.0+abcdef0-dirty"].map(accepts)).toEqual([true, true]);
    expect(["0.1.0+1234567", "0.1.0", ""].map(accepts)).toEqual([false, false, false]);
  });
});
