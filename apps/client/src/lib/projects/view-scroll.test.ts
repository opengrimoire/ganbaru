// @vitest-environment jsdom

import { tick } from "svelte";
import { describe, expect, it } from "vitest";
import { rememberProjectViewScroll } from "./view-scroll";

/** Mount a view with one marked scroller and wait for its position to come back. */
async function mountView(key: string, rowsKept: boolean) {
  const node = document.createElement("div");
  const list = document.createElement("div");
  list.dataset.viewScroll = "list";
  node.append(list);
  const action = rememberProjectViewScroll(node, { key, rowsKept: () => rowsKept });
  await tick();
  await tick();
  return { list, ...action };
}

describe("project view scroll", () => {
  it("returns a view to where it was when its rows stayed loaded", async () => {
    const first = await mountView("primary:a", true);
    first.list.scrollTop = 420;
    first.list.scrollLeft = 30;
    first.list.dispatchEvent(new Event("scroll"));
    first.destroy();

    expect((await mountView("primary:b", true)).list.scrollTop).toBe(0);
    const again = await mountView("primary:a", true);
    expect([again.list.scrollTop, again.list.scrollLeft]).toEqual([420, 30]);
  });

  it("starts at the top when the rows were read again, and forgets the old position", async () => {
    const first = await mountView("primary:c", true);
    first.list.scrollTop = 420;
    first.list.dispatchEvent(new Event("scroll"));
    first.destroy();

    expect((await mountView("primary:c", false)).list.scrollTop).toBe(0);
    expect((await mountView("primary:c", true)).list.scrollTop).toBe(0);
  });
});
