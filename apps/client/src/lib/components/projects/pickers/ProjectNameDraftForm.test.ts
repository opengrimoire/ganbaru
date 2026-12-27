// @vitest-environment jsdom

import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ProjectNameDraftForm from "./ProjectNameDraftForm.svelte";

let target: HTMLDivElement;
let component: ReturnType<typeof mount> | undefined;

function render(props: Partial<Parameters<typeof ProjectNameDraftForm>[1]> = {}): void {
  component = mount(ProjectNameDraftForm, {
    target,
    props: { name: "", placeholder: "Name", onSubmit: () => undefined, ...props },
  });
  flushSync();
}

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
});

describe("ProjectNameDraftForm", () => {
  it("submits once from the save button and never from cancel", () => {
    const onSubmit = vi.fn();
    const onCancel = vi.fn();
    render({ onSubmit, onCancel });

    target.querySelector<HTMLButtonElement>('button[aria-label="Save"]')?.click();
    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onCancel).not.toHaveBeenCalled();

    target.querySelector<HTMLButtonElement>('button[aria-label="Cancel"]')?.click();
    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("places the leading control before the field and the save button after it", () => {
    render({ leading: createRawSnippet(() => ({ render: () => '<button type="button" data-leading>type</button>' })) });

    const controls = [...target.querySelectorAll("button, input")];
    expect(controls.map((control) => control.tagName === "INPUT" ? "field" : control.getAttribute("aria-label") ?? "leading"))
      .toEqual(["leading", "field", "Save"]);
  });
});
