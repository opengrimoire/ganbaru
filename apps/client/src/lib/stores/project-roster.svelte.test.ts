import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import { readProjectRosterAgent, type ProjectRosterAgent } from "$lib/api/project-agents";
import { projectRosterSettled, rosterAgentIds } from "./project-roster.svelte";

const localId = `agent:${"1".repeat(32)}`;
const publishedId = `agent-of:${"B".repeat(32)}:${"1".repeat(32)}`;
const otherPublishedId = `agent-of:${"C".repeat(32)}:${"2".repeat(32)}`;

function rosterAgent(overrides: Partial<ProjectRosterAgent>): ProjectRosterAgent {
  return {
    participantId: publishedId,
    name: "Helper",
    hue: null,
    ownerPersonId: null,
    localAgentId: null,
    available: true,
    removable: true,
    addedAt: "2027-01-01T00:00:00.000Z",
    ...overrides,
  };
}

describe("rosterAgentIds", () => {
  it("offers an own agent under its roster id and the id Chat channels name it by", () => {
    expect(rosterAgentIds([rosterAgent({ localAgentId: localId })])).toEqual(new Set([publishedId, localId]));
  });

  it("leaves out agents the project no longer offers", () => {
    const ids = rosterAgentIds([
      rosterAgent({ participantId: otherPublishedId, available: false }),
      rosterAgent({ participantId: publishedId }),
    ]);
    expect(ids).toEqual(new Set([publishedId]));
  });

  it("offers nothing for an empty roster", () => {
    expect(rosterAgentIds([]).size).toBe(0);
  });
});

describe("readProjectRosterAgent", () => {
  const row = {
    participantId: publishedId,
    name: "Helper",
    hue: 210,
    ownerPersonId: null,
    localAgentId: localId,
    available: true,
    removable: false,
    addedAt: "2027-01-01T00:00:00.000Z",
  };

  it("reads a native roster row", () => {
    expect(readProjectRosterAgent(row, "row")).toEqual(row);
  });

  it("rejects an id that is not an agent", () => {
    expect(() => readProjectRosterAgent({ ...row, participantId: "person:x" }, "row")).toThrow("row.participantId");
  });

  it("rejects a hue outside the color wheel", () => {
    expect(() => readProjectRosterAgent({ ...row, hue: 360 }, "row")).toThrow("row.hue");
  });
});

describe("projectRosterSettled", () => {
  it("holds a view only while the project's first roster read runs", () => {
    expect(projectRosterSettled({ phase: "loading", token: 1, previous: null, answered: false })).toBe(false);
    expect(projectRosterSettled({ phase: "loaded", roster: [] })).toBe(true);
    expect(projectRosterSettled({ phase: "loading", token: 2, previous: [], answered: true })).toBe(true);
  });

  it("never holds a view on a failed or unstarted read, or on a retry after a failure", () => {
    expect(projectRosterSettled({ phase: "failed" })).toBe(true);
    expect(projectRosterSettled({ phase: "idle" })).toBe(true);
    expect(projectRosterSettled({ phase: "loading", token: 3, previous: null, answered: true })).toBe(true);
  });
});
