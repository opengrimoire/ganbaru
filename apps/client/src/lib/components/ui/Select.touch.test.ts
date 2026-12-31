// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import Select from "./Select.svelte";

vi.mock("$lib/platform", async (importOriginal) => {
  const platform = await importOriginal<typeof import("$lib/platform")>();
  return { ...platform, BUILD_PLATFORM_PROFILE: platform.platformProfileFor("android") };
});

describe("Select on phones", () => {
  let component: ReturnType<typeof mount> | undefined;

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    document.body.innerHTML = "";
  });

  it("explains an option with a tap on its help icon and chooses it with a tap beside the icon", async () => {
    const onChange = vi.fn();
    component = mount(Select, {
      target: document.body,
      props: {
        inline: true, ariaLabel: "Language", value: "en", onChange,
        options: [{ value: "automatic", label: "Automatic", help: "For several languages" }, { value: "en", label: "English" }],
      },
    });
    document.querySelector<HTMLButtonElement>("button")?.click();
    await tick();
    document.querySelector("[data-option-help] svg")?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await tick();
    expect(document.querySelector('[role="tooltip"]')?.textContent?.trim()).toBe("For several languages");
    expect(onChange).not.toHaveBeenCalled();
    expect(document.querySelector('[role="listbox"]')).not.toBeNull();

    document.querySelector<HTMLButtonElement>('[role="option"]')?.click();
    await tick();
    expect(onChange).toHaveBeenCalledExactlyOnceWith("automatic");
    expect(document.querySelector('[role="tooltip"]')).toBeNull();
  });
});
