import MessagesSquare from "@lucide/svelte/icons/messages-square";
import { describe, expect, it } from "vitest";
import { translate } from "$lib/i18n/translator.svelte";
import { WORKSPACE_TAB_GROUP_COLORS, kindLocation } from "./model";
import {
  workspaceTabAddressLabel,
  workspaceTabFullLabel,
  workspaceTabGroupColorLabel,
  workspaceTabGroupLabel,
  workspaceTabHasContextSwitcher,
  workspaceTabIcon,
  workspaceTabIconProjectId,
  workspaceTabKindIcon,
  workspaceTabLabel,
  workspaceTabPositionShortcut,
  workspaceTabProject,
} from "./presentation";

describe("workspace tab icons", () => {
  it("marks reply thread tabs with the thread icon and other tabs with their kind", () => {
    const thread = { kind: "chat" as const, projectId: "p", item: { type: "chat-reply-thread" as const, id: "r", channelId: "c" } };
    expect(workspaceTabIcon({ location: thread })).toBe(MessagesSquare);
    expect(workspaceTabIcon({ location: { ...thread, item: { type: "chat-channel", id: "c" } } }))
      .toBe(workspaceTabKindIcon("chat"));
    expect(workspaceTabIcon({ location: kindLocation("notes") })).toBe(workspaceTabKindIcon("notes"));
  });

  it("shows the project icon for any tab inside a project, and the kind icon elsewhere", () => {
    const page = { type: "notes-page" as const, id: "n" };
    expect(workspaceTabIconProjectId({ location: { kind: "notes", projectId: "p", item: page } })).toBe("p");
    expect(workspaceTabIconProjectId({ location: { kind: "projects", projectId: "p", item: null } })).toBe("p");
    expect(workspaceTabIconProjectId({ location: { kind: "notes", projectId: null, item: page } })).toBeNull();
    expect(workspaceTabIconProjectId({ location: { kind: "calendar", projectId: "p", item: null } })).toBeNull();
  });
});

describe("workspace tab context switcher", () => {
  it("has one for Notes, Chat, and any tab inside a project, and none where there is no project to switch from", () => {
    expect(workspaceTabHasContextSwitcher({ location: { kind: "projects", projectId: "p", item: null } })).toBe(true);
    expect(workspaceTabHasContextSwitcher({ location: kindLocation("notes") })).toBe(true);
    expect(workspaceTabHasContextSwitcher({ location: kindLocation("chat") })).toBe(true);
    expect(workspaceTabHasContextSwitcher({ location: kindLocation("projects") })).toBe(false);
    expect(workspaceTabHasContextSwitcher({ location: kindLocation("calendar") })).toBe(false);
    expect(workspaceTabHasContextSwitcher({ location: null })).toBe(false);
  });
});

describe("workspace tab position shortcuts", () => {
  it("numbers the first eight tabs", () => {
    expect(workspaceTabPositionShortcut(0, 3)).toBe("Alt+1");
    expect(workspaceTabPositionShortcut(7, 12)).toBe("Alt+8");
  });

  it("gives the last tab Alt+9 whatever its position", () => {
    expect(workspaceTabPositionShortcut(8, 9)).toBe("Alt+9");
    expect(workspaceTabPositionShortcut(11, 12)).toBe("Alt+9");
  });

  it("leaves tabs between the eighth and the last without a shortcut", () => {
    expect(workspaceTabPositionShortcut(8, 12)).toBeNull();
    expect(workspaceTabPositionShortcut(10, 12)).toBeNull();
  });

  it("keeps a short strip's last tab on its own number", () => {
    expect(workspaceTabPositionShortcut(2, 3)).toBe("Alt+3");
  });
});

describe("workspace tab project names", () => {
  const notes = { kind: "notes" as const, projectId: "p1", item: null };

  it("shows the project for every kind except Calendar", () => {
    expect(workspaceTabProject({ location: notes, projectTitle: "Alpha" })).toBe("Alpha");
    expect(workspaceTabProject({ location: { kind: "calendar", projectId: "p1", item: null }, projectTitle: "Alpha" }))
      .toBeNull();
  });

  it("shows no project for a tab outside one, even with a stale cached name", () => {
    expect(workspaceTabProject({ location: { ...notes, projectId: null }, projectTitle: "Alpha" })).toBeNull();
    expect(workspaceTabProject({ location: notes, projectTitle: null })).toBeNull();
  });

  it("puts the project in parentheses after the label in the full name", () => {
    expect(workspaceTabFullLabel({ location: notes, title: "Roadmap", projectTitle: "Alpha" }, translate))
      .toBe("Roadmap (Alpha)");
    expect(workspaceTabFullLabel({ location: kindLocation("calendar"), title: null, projectTitle: null }, translate))
      .toBe("Calendar");
    expect(workspaceTabFullLabel({ location: notes, title: null, projectTitle: "Alpha" }, translate))
      .toBe("Notes (Alpha)");
  });

  it("labels a tab with the place it shows, leaving the project to its icon", () => {
    expect(workspaceTabLabel({ location: notes, title: "Roadmap" }, translate)).toBe("Roadmap");
  });

  it("falls back to the kind name for a tab without a place name", () => {
    expect(workspaceTabLabel({ location: { kind: "calendar", projectId: "p1", item: null }, title: null }, translate))
      .toBe("Calendar");
    expect(workspaceTabLabel({ location: kindLocation("notes"), title: null }, translate)).toBe("Notes");
    expect(workspaceTabLabel({ location: notes, title: null }, translate)).toBe("Notes");
  });

  it("labels a tab that has not gone anywhere as a new tab, with no project", () => {
    const blank = { location: null, title: null, projectTitle: null };
    expect(workspaceTabLabel(blank, translate)).toBe(translate("titleBar.tab.newTab"));
    expect(workspaceTabFullLabel(blank, translate)).toBe(translate("titleBar.tab.newTab"));
    expect(workspaceTabProject(blank)).toBeNull();
  });
});

describe("workspace tab address labels", () => {
  const projectPlace = (type: "chat-channel" | "notes-page") => ({
    kind: "projects" as const,
    projectId: "p1",
    item: { type: "project-view" as const, id: "v1", place: { type, id: "x" } },
  });

  it("writes a channel as #name, on its own or inside a project's Chat view", () => {
    const channel = { kind: "chat" as const, projectId: "p1", item: { type: "chat-channel" as const, id: "c" } };
    expect(workspaceTabAddressLabel({ location: channel, title: "general" }, translate)).toBe("#general");
    expect(workspaceTabAddressLabel({ location: projectPlace("chat-channel"), title: "general" }, translate)).toBe("#general");
  });

  it("leaves other places, reply threads, and unnamed channels as their tab label", () => {
    const thread = { kind: "chat" as const, projectId: "p1", item: { type: "chat-reply-thread" as const, id: "r", channelId: "c" } };
    expect(workspaceTabAddressLabel({ location: projectPlace("notes-page"), title: "Roadmap" }, translate)).toBe("Roadmap");
    expect(workspaceTabAddressLabel({ location: thread, title: "Thread" }, translate)).toBe("Thread");
    expect(workspaceTabAddressLabel({ location: projectPlace("chat-channel"), title: null }, translate))
      .toBe(workspaceTabLabel({ location: projectPlace("chat-channel"), title: null }, translate));
  });
});

describe("workspace tab group names", () => {
  it("names every group color and falls back for other palette slots", () => {
    const names = WORKSPACE_TAB_GROUP_COLORS.map((color) => workspaceTabGroupColorLabel(color, translate));
    expect(new Set(names).size).toBe(WORKSPACE_TAB_GROUP_COLORS.length);
    expect(names).not.toContain(translate("titleBar.group.color"));
    expect(workspaceTabGroupColorLabel(0, translate)).toBe(translate("titleBar.group.color"));
  });

  it("shows a generic name for a group without a title", () => {
    expect(workspaceTabGroupLabel({ title: "Work" }, translate)).toBe("Work");
    expect(workspaceTabGroupLabel({ title: "" }, translate)).toBe(translate("titleBar.group.unnamed"));
  });
});
