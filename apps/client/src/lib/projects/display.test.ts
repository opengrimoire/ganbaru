import { describe, expect, it } from "vitest";
import {
  contrastRatio,
  hexToRgb,
  relativeLuminance,
} from "$lib/color/math";
import { darkTheme, lightTheme } from "$lib/themes";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import {
  projectTagColorDotStyle,
  projectTagColorSwatchClass,
  projectPriorityBadgeClass,
  projectPriorityLabel,
  projectStatusBadgeClass,
  projectStatusBadgeStyle,
  projectTaskArchivedBadgeClass,
  projectTaskHistoryEventLabel,
  projectTaskHistoryFieldLabel,
  projectTaskHistoryMeta,
  type PersonLabelLookup,
} from "./display";
import type { ProjectTaskChangeEvent } from "./types";

const t = ((key, ...args) => translateFromPartialCatalog({}, key, ...args)) as Translate;

function styleHex(style: string, property: "background-color" | "color"): string {
  const match = new RegExp(`(?:^|;\\s*)${property}: (#[0-9a-f]{6});`, "i").exec(style);
  if (!match) throw new Error(`Missing ${property} in style: ${style}`);
  return match[1];
}

describe("project display helpers", () => {
  it("returns localized priority labels", () => {
    expect(projectPriorityLabel("urgent", t)).toBe("Urgent");
    expect(projectPriorityLabel("normal", t)).toBe("Normal");
  });

  it("returns task archive badge classes", () => {
    expect(projectTaskArchivedBadgeClass({ archivedAt: "2026-06-21T00:00:00.000Z" })).toContain("muted");
    expect(projectTaskArchivedBadgeClass({ archivedAt: undefined })).toContain("emerald");
  });

  it("returns status and priority tone classes", () => {
    expect(projectStatusBadgeClass(undefined)).toContain("muted");
    expect(projectStatusBadgeClass({
      id: "status-a",
      projectId: "project-a",
      name: "Blocked",
      category: "blocked",
      color: 2,
      orderKey: "1000",
      terminal: false,
      createdAt: "2026-06-21T00:00:00.000Z",
      updatedAt: "2026-06-21T00:00:00.000Z",
    })).toBe("");
    expect(projectPriorityBadgeClass("high")).toContain("amber");
  });

  it("returns readable status badge colors from the event palette", () => {
    const style = projectStatusBadgeStyle({
      id: "status-a",
      projectId: "project-a",
      name: "Blocked",
      category: "blocked",
      color: 2,
      orderKey: "1000",
      terminal: false,
      createdAt: "2026-06-21T00:00:00.000Z",
      updatedAt: "2026-06-21T00:00:00.000Z",
    }, lightTheme);

    expect(style).toContain("background-color: #");
    expect(style).toContain("color: #");
    expect(style).not.toContain("border-color");
  });

  it("keeps blocked status text light and subtly red-tinted on dark themes", () => {
    const style = projectStatusBadgeStyle({
      id: "status-a",
      projectId: "project-a",
      name: "Blocked",
      category: "blocked",
      color: 2,
      orderKey: "1000",
      terminal: false,
      createdAt: "2026-06-21T00:00:00.000Z",
      updatedAt: "2026-06-21T00:00:00.000Z",
    }, darkTheme);
    const background = styleHex(style, "background-color");
    const foreground = styleHex(style, "color");
    const foregroundRgb = hexToRgb(foreground);
    if (!foregroundRgb) throw new Error(`Invalid foreground color: ${foreground}`);

    expect(relativeLuminance(foreground)).toBeGreaterThan(relativeLuminance(background));
    expect(contrastRatio(background, foreground)).toBeGreaterThanOrEqual(4.5);
    expect(foregroundRgb.r).toBeGreaterThan(foregroundRgb.g);
    expect(foregroundRgb.r).toBeGreaterThan(foregroundRgb.b);
    expect(foregroundRgb.r - foregroundRgb.g).toBeLessThanOrEqual(40);
  });

  it("keeps blocked status text dark and subtly red-tinted on light themes", () => {
    const style = projectStatusBadgeStyle({
      id: "status-a",
      projectId: "project-a",
      name: "Blocked",
      category: "blocked",
      color: 2,
      orderKey: "1000",
      terminal: false,
      createdAt: "2026-06-21T00:00:00.000Z",
      updatedAt: "2026-06-21T00:00:00.000Z",
    }, lightTheme);
    const background = styleHex(style, "background-color");
    const foreground = styleHex(style, "color");
    const foregroundRgb = hexToRgb(foreground);
    if (!foregroundRgb) throw new Error(`Invalid foreground color: ${foreground}`);

    expect(relativeLuminance(foreground)).toBeLessThan(relativeLuminance(background));
    expect(contrastRatio(background, foreground)).toBeGreaterThanOrEqual(4.5);
    expect(foregroundRgb.r).toBeGreaterThan(foregroundRgb.g);
    expect(foregroundRgb.r).toBeGreaterThan(foregroundRgb.b);
    expect(foregroundRgb.r - foregroundRgb.g).toBeLessThanOrEqual(60);
  });

  it("returns label swatch styling only when a palette color exists", () => {
    expect(projectTagColorSwatchClass(undefined)).toContain("muted");
    expect(projectTagColorDotStyle(undefined, lightTheme)).toBe("");
    expect(projectTagColorDotStyle(2, lightTheme)).toMatch(/^background-color: #[0-9a-f]{6};$/i);
  });

});

describe("task history people", () => {
  const people: PersonLabelLookup = (personId) => {
    if (personId === "person:own") return { name: null, isSelf: true };
    if (personId === "person:ana") return { name: "Ana", isSelf: false };
    return null;
  };

  function change(partial: Partial<ProjectTaskChangeEvent>): ProjectTaskChangeEvent {
    return { id: "e1", taskId: "t1", eventType: "updated", fieldName: "assignees", occurredAt: "2026-11-27T10:00:00.000Z", ...partial };
  }

  it("names who was assigned or taken off, reading the viewer as you and an unknown id as someone", () => {
    expect(projectTaskHistoryEventLabel(change({ newValue: "person:ana" }), t, people)).toBe("Assigned to Ana");
    expect(projectTaskHistoryEventLabel(change({ newValue: "person:own" }), t, people)).toBe("Assigned to you");
    expect(projectTaskHistoryEventLabel(change({ oldValue: "person:ana" }), t, people)).toBe("Took Ana off");
    expect(projectTaskHistoryEventLabel(change({ oldValue: "person:own" }), t, people)).toBe("Took you off");
    expect(projectTaskHistoryEventLabel(change({ newValue: "person:stranger" }), t, people)).toBe("Assigned to someone");
    expect(projectTaskHistoryEventLabel(change({ newValue: "person:ana" }), t)).toBe("Assigned to someone");
  });

  it("names who was asked to review or taken off reviewers, apart from assignments", () => {
    const review = (partial: Partial<ProjectTaskChangeEvent>) => change({ fieldName: "reviewers", ...partial });
    expect(projectTaskHistoryEventLabel(review({ newValue: "person:ana" }), t, people)).toBe("Asked Ana to review");
    expect(projectTaskHistoryEventLabel(review({ newValue: "person:own" }), t, people)).toBe("Asked you to review");
    expect(projectTaskHistoryEventLabel(review({ oldValue: "person:ana" }), t, people)).toBe("Took Ana off reviewers");
    expect(projectTaskHistoryEventLabel(review({ oldValue: "person:own" }), t, people)).toBe("Took you off reviewers");
    expect(projectTaskHistoryEventLabel(review({ newValue: "person:stranger" }), t, people)).toBe("Asked someone to review");
    expect(projectTaskHistoryFieldLabel("reviewers", t)).toBe("Reviewers");
  });

  it("names the members a person field lists and keeps its outside names and other fields as written", () => {
    const ana = `person:${"a".repeat(32)}`;
    const own = `person:${"o".repeat(32)}`;
    const named: PersonLabelLookup = (personId) => {
      if (personId === own) return { name: null, isSelf: true };
      if (personId === ana) return { name: "Ana", isSelf: false };
      return null;
    };
    const field = (partial: Partial<ProjectTaskChangeEvent>) => change({ fieldName: "custom_field:Owner", ...partial });
    expect(projectTaskHistoryEventLabel(field({ newValue: `${ana}, Dana, ${own}` }), t, named)).toBe("Owner: empty to Ana, Dana, You");
    expect(projectTaskHistoryEventLabel(field({ oldValue: `person:${"z".repeat(32)}`, newValue: "Dana" }), t, named)).toBe("Owner: someone to Dana");
    expect(projectTaskHistoryEventLabel(change({ fieldName: "unmapped_field", oldValue: ana, newValue: "x" }), t, named)).toBe(`unmapped_field: ${ana} to x`);
  });

  it("names agents a task or a person field names, and a removed agent when nothing names it", () => {
    const builder = `agent:${"0b".repeat(16)}`;
    const removed = `agent:${"0c".repeat(16)}`;
    const named: PersonLabelLookup = (participantId) => (participantId === builder ? { name: "Builder", isSelf: false } : null);
    expect(projectTaskHistoryEventLabel(change({ newValue: builder }), t, named)).toBe("Assigned to Builder");
    expect(projectTaskHistoryEventLabel(change({ fieldName: "reviewers", oldValue: removed }), t, named)).toBe("Took a removed agent off reviewers");
    const field = change({ fieldName: "custom_field:Owner", newValue: `${builder}, Dana, ${removed}` });
    expect(projectTaskHistoryEventLabel(field, t, named)).toBe("Owner: empty to Builder, Dana, a removed agent");
  });

  it("adds the person who made a change after its time, and leaves an event without an actor as the time only", () => {
    expect(projectTaskHistoryMeta(change({ actorPersonId: "person:ana" }), "Today", t, people)).toBe("Today, by Ana");
    expect(projectTaskHistoryMeta(change({ actorPersonId: "person:own" }), "Today", t, people)).toBe("Today, by you");
    expect(projectTaskHistoryMeta(change({ actorPersonId: "person:stranger" }), "Today", t, people)).toBe("Today, by someone");
    expect(projectTaskHistoryMeta(change({}), "Today", t, people)).toBe("Today");
  });
});
