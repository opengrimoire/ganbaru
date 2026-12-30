import { describe, expect, it } from "vitest";
import type { LocalRootBinding } from "$lib/music/library/contracts";
import { itemBindingProblem } from "./binding-status";

const bindings: LocalRootBinding[] = [
  { rootId: "bound", folderPath: "/music", status: "available" },
  { rootId: "remote", folderPath: null, status: "unbound" },
  { rootId: "moved", folderPath: "/gone", status: "missing" },
];

describe("item binding problem", () => {
  it("reports a root that has no folder on this device as unbound", () => {
    expect(itemBindingProblem({ sourceKind: "local-file", localRootId: "remote", fileReceived: false }, bindings)).toBe("unbound");
  });

  it("reports nothing for a synced copy, which plays without its folder", () => {
    expect(itemBindingProblem({ sourceKind: "local-file", localRootId: "remote", fileReceived: true }, bindings)).toBeNull();
  });

  it("keeps a bound root whose folder disappeared distinct from an unbound one", () => {
    expect(itemBindingProblem({ sourceKind: "local-file", localRootId: "moved", fileReceived: false }, bindings)).toBe("missing");
  });

  it("reports nothing for available roots, unread roots, YouTube items, and items without a root", () => {
    expect(itemBindingProblem({ sourceKind: "local-file", localRootId: "bound", fileReceived: false }, bindings)).toBeNull();
    expect(itemBindingProblem({ sourceKind: "local-file", localRootId: "unread", fileReceived: false }, bindings)).toBeNull();
    expect(itemBindingProblem({ sourceKind: "youtube-video", localRootId: "remote", fileReceived: false }, bindings)).toBeNull();
    expect(itemBindingProblem({ sourceKind: "local-file", localRootId: null, fileReceived: false }, bindings)).toBeNull();
  });
});
