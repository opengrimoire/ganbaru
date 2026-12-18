// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatChannelRead } from "$lib/chat/contracts";
import { readChatSidebarSections, saveChatSidebarSections } from "$lib/chat/channel-sections";
import { getChat } from "$lib/stores/chat.svelte";
import { getChatSidebarOrder } from "$lib/stores/chat/sidebar-order.svelte";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { TOUCH_LONG_PRESS_MS } from "$lib/utils/touch-hold";
import ChatChannelRail from "./ChatChannelRail.svelte";

const projectState = vi.hoisted(() => ({
  store: { selectedProjectId: "project-1" as string | null, projects: [{ id: "project-1", name: "Ganbaru" }] },
}));

vi.mock("$lib/stores/projects.svelte", () => ({
  getProjects: () => projectState.store,
  useProjects: () => projectState.store,
  getProjectsStore: () => projectState.store,
}));

vi.mock("$lib/components/ui/picker-presentation", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/components/ui/picker-presentation")>()),
  TOUCH_MENUS: true,
}));

describe("ChatChannelRail on phones", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | null;

  beforeEach(() => {
    localStorage.clear();
    setActiveVaultIdentity("vault-a");
    const chat = getChat();
    chat.activeChannels = [channel("channel-general", "general"), channel("channel-design", "design")];
    chat.archivedChannels = [];
    chat.channelsLoading = false;
    chat.selectedChannelId = "channel-general";
    chat.channelArchiveOpen = false;
    chat.reviewQueue = null;
    saveChatSidebarSections("project-1", [{ id: "section-design", name: "Design", collapsed: false, channelIds: ["channel-design"] }]);
    target = document.createElement("div");
    document.body.appendChild(target);
    component = null;
  });

  afterEach(async () => {
    vi.useRealTimers();
    if (component) await unmount(component);
    target.remove();
    setActiveVaultIdentity(null);
  });

  it("opens channel actions in a titled sheet and moves the channel from an inline destination list", async () => {
    component = mount(ChatChannelRail, {
      target,
      props: { expanded: true, showCollapsedStrip: true, onExpand: vi.fn(), onCollapse: vi.fn() },
    });
    await tick();
    target.querySelector<HTMLButtonElement>(".channel-row-group .explorer-row-action")?.click();
    await tick();

    const sheetMenu = document.querySelector<HTMLElement>('.channel-context-menu[role="menu"]');
    expect(sheetMenu).not.toBeNull();
    expect(target.contains(sheetMenu)).toBe(false);
    expect(sheetMenu?.getAttribute("aria-label")).toBe("general");

    const moveTrigger = [...sheetMenu!.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')]
      .find((item) => item.textContent?.trim() === "Move to");
    moveTrigger?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    moveTrigger?.click();
    await tick();
    expect(moveTrigger?.getAttribute("aria-expanded")).toBe("true");
    expect(document.querySelector(".channel-context-menu")).not.toBeNull();

    const destinations = [...document.querySelectorAll<HTMLButtonElement>('.channel-move-menu [role="menuitem"]')];
    expect(destinations.map((button) => button.textContent?.trim())).toEqual(["Channels", "Design"]);
    destinations[1]?.click();
    await tick();
    expect(document.querySelector(".channel-context-menu")).toBeNull();
    expect(readChatSidebarSections("project-1")[0]?.channelIds).toContain("channel-general");
  });

  it("opens section actions in a titled sheet from a long press on a section heading", async () => {
    component = mount(ChatChannelRail, {
      target,
      props: { expanded: true, showCollapsedStrip: true, onExpand: vi.fn(), onCollapse: vi.fn() },
    });
    await tick();
    const headings = [...target.querySelectorAll<HTMLButtonElement>(".section-toggle")];
    const longPress = (label: string) => headings
      .find((button) => button.textContent?.trim() === label)
      ?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));

    longPress("Design");
    await tick();
    expect(document.querySelector('.section-context-menu[role="menu"]')?.getAttribute("aria-label")).toBe("Design");

    longPress("Channels");
    await tick();
    expect(document.querySelectorAll(".section-context-menu")).toHaveLength(1);
    expect(document.querySelector('.section-context-menu[role="menu"]')?.getAttribute("aria-label")).toBe("Channels");
  });

  it("opens channel actions as a touch hold lifts the row, keeps them on a still release, and drags once the finger moves", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    component = mount(ChatChannelRail, {
      target,
      props: { expanded: true, showCollapsedStrip: true, onExpand: vi.fn(), onCollapse: vi.fn() },
    });
    await tick();
    const general = [...target.querySelectorAll<HTMLButtonElement>(".channel-row")]
      .find((button) => button.textContent?.trim() === "general");
    const designHeading = target.querySelector<HTMLElement>('[data-chat-section-drop="section-design"] .section-heading');
    if (!general || !designHeading) throw new Error("Rail rows are missing");
    document.elementFromPoint = vi.fn(() => designHeading);
    const touch = (element: EventTarget, type: string, clientY: number) => element.dispatchEvent(
      new PointerEvent(type, { bubbles: true, button: 0, pointerId: 7, isPrimary: true, pointerType: "touch", clientX: 20, clientY }),
    );

    touch(general, "pointerdown", 10);
    vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS);
    await tick();
    expect(document.querySelector('.channel-context-menu[role="menu"]')?.getAttribute("aria-label")).toBe("general");
    touch(window, "pointermove", 14);
    touch(window, "pointerup", 14);
    await tick();
    expect(document.querySelector('.channel-context-menu[role="menu"]')?.getAttribute("aria-label")).toBe("general");
    expect(readChatSidebarSections("project-1")[0]?.channelIds).toEqual(["channel-design"]);
    // The release click that follows a hold is swallowed until the current task ends.
    vi.advanceTimersByTime(0);

    [...document.querySelectorAll<HTMLButtonElement>('.channel-context-menu [role="menuitem"]')]
      .find((item) => item.textContent?.trim() === "Add to favorites")
      ?.click();
    await tick();
    expect(document.querySelector(".channel-context-menu")).toBeNull();

    touch(general, "pointerdown", 10);
    vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS);
    await tick();
    expect(document.querySelector(".channel-context-menu")).not.toBeNull();
    touch(window, "pointermove", 60);
    await tick();
    expect(document.querySelector(".channel-context-menu")).toBeNull();
    touch(window, "pointerup", 60);
    await tick();
    expect(document.querySelector(".channel-context-menu")).toBeNull();
    expect(readChatSidebarSections("project-1")[0]?.channelIds).toEqual(["channel-design", "channel-general"]);
  });

  it("opens section actions as a touch hold lifts a section heading in the custom order", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    saveChatSidebarSections("project-1", [
      { id: "section-design", name: "Design", collapsed: false, channelIds: ["channel-design"] },
      { id: "section-ops", name: "Ops", collapsed: false, channelIds: [] },
    ]);
    getChatSidebarOrder().setProjectOrder("project-1", "custom");
    try {
      component = mount(ChatChannelRail, {
        target,
        props: { expanded: true, showCollapsedStrip: true, onExpand: vi.fn(), onCollapse: vi.fn() },
      });
      await tick();
      const design = [...target.querySelectorAll<HTMLButtonElement>(".section-toggle")]
        .find((button) => button.textContent?.trim() === "Design");
      if (!design) throw new Error("Section heading is missing");
      const touch = (element: EventTarget, type: string, clientY: number) => element.dispatchEvent(
        new PointerEvent(type, { bubbles: true, button: 0, pointerId: 8, isPrimary: true, pointerType: "touch", clientX: 20, clientY }),
      );

      touch(design, "pointerdown", 10);
      vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS);
      await tick();
      expect(document.querySelector('.section-context-menu[role="menu"]')?.getAttribute("aria-label")).toBe("Design");
      touch(window, "pointermove", 13);
      touch(window, "pointerup", 13);
      await tick();
      vi.advanceTimersByTime(0);
      await tick();

      expect(document.querySelector('.section-context-menu[role="menu"]')?.getAttribute("aria-label")).toBe("Design");
      expect(readChatSidebarSections("project-1").map((section) => section.id)).toEqual(["section-design", "section-ops"]);
    } finally {
      getChatSidebarOrder().setProjectOrder("project-1", null);
    }
  });
});

function channel(id: string, name: string): ChatChannelRead {
  const timestamp = "2026-08-05T12:00:00.000Z";
  return {
    id,
    conversationId: `conversation-${id}`,
    projectId: "project-1",
    name,
    topic: `${name} channel`,
    isDefault: name === "general",
    memberships: [],
    messageCount: 0,
    unreadCount: 0,
    unreadReplyCount: 0,
    unseenFailure: false,
    audience: "project",
    latestPreview: null,
    lastActivityAt: timestamp,
    attentionState: null,
    revision: 1,
    archivedAt: null,
    createdAt: timestamp,
    updatedAt: timestamp,
  };
}
