import { describe, expect, it } from "vitest";
import { translate } from "$lib/i18n/translator.svelte";
import { tabFilterItems } from "./tab-filter";

describe("tab filter items", () => {
  const channel = {
    kind: "projects" as const,
    projectId: "p1",
    item: { type: "project-view" as const, id: "v1", place: { type: "chat-channel" as const, id: "c1" } },
  };

  it("names a channel with its mark and routes it through its group, project, and Chat", () => {
    const tab = { id: "a", location: channel, title: "general", projectTitle: "Alpha", groupId: "g1" };
    expect(tabFilterItems([tab], [{ id: "g1", title: "Work" }], translate))
      .toEqual([{ id: "a", title: "#general", route: ["Work", "Alpha", "Chat"] }]);
  });

  it("leaves out an unnamed group, a missing project, and the kind of a tab outside Notes and Chat", () => {
    const list = { kind: "projects" as const, projectId: "p1", item: { type: "project-view" as const, id: "v2" } };
    const items = tabFilterItems([
      { id: "a", location: list, title: "List", projectTitle: null, groupId: "g1" },
      { id: "b", location: null, title: null, projectTitle: null, groupId: null },
    ], [{ id: "g1", title: "" }], translate);
    expect(items).toEqual([
      { id: "a", title: "List", route: [] },
      { id: "b", title: translate("titleBar.tab.newTab"), route: [] },
    ]);
  });

  it("routes a note open in Notes through Notes", () => {
    const note = { kind: "notes" as const, projectId: "p1", item: { type: "notes-page" as const, id: "n1" } };
    expect(tabFilterItems([{ id: "a", location: note, title: "Plan", projectTitle: "Alpha", groupId: null }], [], translate))
      .toEqual([{ id: "a", title: "Plan", route: ["Alpha", "Notes"] }]);
  });
});
