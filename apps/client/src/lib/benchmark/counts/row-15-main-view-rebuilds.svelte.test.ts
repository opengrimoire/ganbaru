// @vitest-environment jsdom

/**
 * Scoreboard row 15: main views rebuilt when switching away from a view and back (desktop).
 *
 * Mounts the real `WorkspaceSplitView`, which keys each pane's view, with panes from the real
 * `workspaceShownPanes` as `App.svelte` derives them. The content snippet stands in for the four main views and
 * counts how often each is set up, with the kept view limit `App.svelte` passes. This covers the pane keying and the
 * kept views; the `{#if}` chain inside the `App.svelte` snippet picks one view per pane, so a kept pane keeps its view.
 */
import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { View } from "$lib/navigation";
import WorkspaceSplitView from "$lib/components/workspace-tabs/WorkspaceSplitView.svelte";
import { DESKTOP_KEPT_VIEW_LIMIT } from "$lib/workspace-tabs/kept-panes";
import { workspaceShownPanes, type WorkspaceShownPane, type WorkspaceShownTab } from "$lib/workspace-tabs/shown-panes";
import { reportCount } from "../bench-kit/timer";

/** jsdom has no ResizeObserver; the split view only uses it to measure its area. */
class StubResizeObserver {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

const SOURCES = { scopeOf: () => "primary" as const, contentViewIn: () => null };

/** Mount the split view over reactive shown tabs and count view setups and teardowns. */
function mountSplitView(initial: WorkspaceShownTab, keptViewLimit = DESKTOP_KEPT_VIEW_LIMIT) {
  const shell = $state({ active: initial, reloads: { primary: 0, secondary: 0 } });
  const panes = $derived<WorkspaceShownPane[]>(workspaceShownPanes(shell.active, null, false, SOURCES));
  const setups = new Map<View, number>();
  const teardowns = new Map<View, number>();
  const content = createRawSnippet((pane: () => WorkspaceShownPane) => ({
    render: () => `<section data-view="${pane().view}"></section>`,
    setup: () => {
      const view = pane().view;
      if (view === null) return;
      setups.set(view, (setups.get(view) ?? 0) + 1);
      return () => teardowns.set(view, (teardowns.get(view) ?? 0) + 1);
    },
  }));
  const target = document.createElement("div");
  document.body.append(target);
  const component = mount(WorkspaceSplitView, {
    target,
    props: {
      get panes() {
        return panes;
      },
      split: null,
      focusedTabId: "tab-a",
      onFocusPane: () => undefined,
      onResize: () => undefined,
      keptViewLimit,
      get reloads() {
        return shell.reloads;
      },
      content,
    },
  });
  flushSync();
  return {
    show(tab: WorkspaceShownTab) {
      shell.active = tab;
      flushSync();
    },
    reload() {
      shell.reloads = { ...shell.reloads, primary: shell.reloads.primary + 1 };
      flushSync();
    },
    /** The pane root holding a view, which a kept view leaves hidden and inert. */
    paneOf: (view: View) => target.querySelector(`[data-view="${view}"]`)?.closest<HTMLElement>("[data-workspace-pane]") ?? null,
    setups: (view: View) => setups.get(view) ?? 0,
    teardowns: (view: View) => teardowns.get(view) ?? 0,
    destroy() {
      unmount(component);
      target.remove();
    },
  };
}

describe("row 15: main views rebuilt on a switch away and back", () => {
  let destroy: (() => void) | undefined;

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", StubResizeObserver);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    destroy?.();
    destroy = undefined;
  });

  it("keeps Calendar when one tab goes to Projects and back", () => {
    const shell = mountSplitView({ id: "tab-a", kind: "calendar" });
    destroy = shell.destroy;
    expect(shell.setups("calendar")).toBe(1);

    shell.show({ id: "tab-a", kind: "projects" });
    expect(shell.setups("projects")).toBe(1);
    expect(shell.teardowns("calendar")).toBe(0);

    shell.show({ id: "tab-a", kind: "calendar" });
    const rebuilds = shell.setups("calendar") - 1;
    reportCount("row 15 main views rebuilt (same tab)", { rebuilds });
    expect(rebuilds).toBe(0);
    expect(shell.teardowns("calendar")).toBe(0);
  });

  it("keeps Calendar when the user activates a Notes tab and returns to the Calendar tab", () => {
    const shell = mountSplitView({ id: "tab-a", kind: "calendar" });
    destroy = shell.destroy;

    shell.show({ id: "tab-b", kind: "notes" });
    expect(shell.setups("notes")).toBe(1);
    shell.show({ id: "tab-a", kind: "calendar" });
    const rebuilds = shell.setups("calendar") - 1;
    reportCount("row 15 main views rebuilt (tab switch)", { rebuilds });
    expect(rebuilds).toBe(0);
    expect(shell.teardowns("calendar")).toBe(0);
  });

  it("keeps a view mounted when switching between two tabs of that view", () => {
    const shell = mountSplitView({ id: "tab-a", kind: "chat" });
    destroy = shell.destroy;
    shell.show({ id: "tab-b", kind: "chat" });
    shell.show({ id: "tab-a", kind: "chat" });
    expect(shell.setups("chat")).toBe(1);
  });
});

describe("kept main views", () => {
  let destroy: (() => void) | undefined;

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", StubResizeObserver);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    destroy?.();
    destroy = undefined;
  });

  it("hides a kept view and makes it inert, and shows it again on return", () => {
    const shell = mountSplitView({ id: "tab-a", kind: "calendar" });
    destroy = shell.destroy;
    shell.show({ id: "tab-a", kind: "projects" });
    const calendar = shell.paneOf("calendar");
    expect(calendar?.classList.contains("hidden")).toBe(true);
    expect(calendar?.inert).toBe(true);
    expect(shell.paneOf("projects")?.inert).toBe(false);

    shell.show({ id: "tab-a", kind: "calendar" });
    expect(shell.paneOf("calendar")).toBe(calendar);
    expect(calendar?.classList.contains("hidden")).toBe(false);
    expect(calendar?.inert).toBe(false);
  });

  it("drops the least recently shown view once more views are kept than the limit allows", () => {
    const shell = mountSplitView({ id: "tab-a", kind: "calendar" }, 2);
    destroy = shell.destroy;
    shell.show({ id: "tab-a", kind: "projects" });
    shell.show({ id: "tab-a", kind: "notes" });
    expect(shell.teardowns("calendar")).toBe(0);

    shell.show({ id: "tab-a", kind: "chat" });
    expect(shell.teardowns("calendar")).toBe(1);
    expect(shell.teardowns("projects")).toBe(0);
    expect(shell.teardowns("notes")).toBe(0);
  });

  it("destroys every view when no views are kept", () => {
    const shell = mountSplitView({ id: "tab-a", kind: "calendar" }, 0);
    destroy = shell.destroy;
    shell.show({ id: "tab-a", kind: "projects" });
    expect(shell.teardowns("calendar")).toBe(1);
  });

  it("drops a kept view when its pane reloads", () => {
    const shell = mountSplitView({ id: "tab-a", kind: "calendar" });
    destroy = shell.destroy;
    shell.show({ id: "tab-a", kind: "projects" });
    shell.reload();
    expect(shell.teardowns("calendar")).toBe(1);
    expect(shell.setups("projects")).toBe(2);
  });
});
