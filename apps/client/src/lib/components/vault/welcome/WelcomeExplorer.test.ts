// @vitest-environment jsdom

import FileText from "@lucide/svelte/icons/file-text";
import SquarePen from "@lucide/svelte/icons/square-pen";
import { mount, unmount, type ComponentProps } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import WelcomeExplorer from "./WelcomeExplorer.svelte";

const ITEMS = [
  { key: "first", label: "First", icon: FileText },
  { key: "second", label: "Second", icon: FileText },
];

describe("welcome explorer drawing", () => {
  let root: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  function draw(props: Partial<ComponentProps<typeof WelcomeExplorer>>): HTMLDivElement {
    root = document.createElement("div");
    document.body.append(root);
    component = mount(WelcomeExplorer, { target: root, props: { items: ITEMS, searchLabel: "Search", ...props } });
    return root;
  }

  afterEach(async () => {
    if (component) await unmount(component);
    root?.remove();
    component = undefined;
    root = undefined;
  });

  it("shows the actions button only on the desktop row under the pointer, and keeps its room on the others", () => {
    const drawn = draw({ canvasWidth: 900, expanded: 1, hovered: (name) => name === "explorer:second" });
    const actions = [...drawn.querySelectorAll<HTMLElement>(".explorer-row .explorer-row-action")];
    expect(actions.map((action) => action.style.opacity)).toEqual(["0", "1"]);
  });

  it("draws no actions button on phone rows, which open their actions with a long press", () => {
    expect(draw({}).querySelector(".explorer-row-action")).toBeNull();
  });

  it("puts a phone's tools in a toolbar over the rows, and starts with the rows when there are none", async () => {
    const withTools = draw({ tools: [SquarePen] });
    expect(withTools.querySelectorAll(".explorer-toolbar .explorer-icon")).toHaveLength(1);
    expect(withTools.querySelector(".explorer-panel-rows-first")).toBeNull();
    if (component) await unmount(component);
    withTools.remove();

    const without = draw({});
    expect(without.querySelector(".explorer-toolbar")).toBeNull();
    expect(without.querySelector(".explorer-panel-rows-first")).not.toBeNull();
  });

  it("puts the empty sections' headings after the rows", () => {
    const drawn = draw({ heading: "Channels", emptySections: [{ key: "direct", label: "Direct messages" }] });
    const parts = [...drawn.querySelectorAll(".section-heading, .explorer-row")].map((part) => part.textContent?.trim());
    expect(parts).toEqual(["Channels", "First", "Second", "Direct messages"]);
  });
});
