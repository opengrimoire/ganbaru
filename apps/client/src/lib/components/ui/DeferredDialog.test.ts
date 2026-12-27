// @vitest-environment jsdom

import { flushSync, mount, unmount, type Component } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import DeferredDialog from "./DeferredDialog.svelte";
import Notice from "./Notice.svelte";

type DialogProps = Record<string, unknown>;
type DialogModule = { default: Component<DialogProps> };

/** Stands for the loaded dialog, whose message shows that the props arrived. */
const Dialog = Notice as Component<DialogProps>;

let mounted: ReturnType<typeof mount> | null = null;

afterEach(async () => {
  if (mounted) await unmount(mounted);
  mounted = null;
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

function render(load: () => Promise<DialogModule>, onClose = vi.fn()): void {
  mounted = mount(DeferredDialog, {
    target: document.body,
    props: { load, dialogProps: { message: "The dialog is open" }, label: "Timezones", onClose },
  });
}

function button(label: string): HTMLButtonElement {
  const found = document.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);
  if (!found) throw new Error(`No ${label} button`);
  return found;
}

async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve));
  flushSync();
}

it("shows nothing while the dialog loads, then the dialog with its props", async () => {
  render(async () => ({ default: Dialog }));
  flushSync();
  expect(document.body.textContent).toBe("");
  await settle();
  expect(document.body.textContent).toContain("The dialog is open");
});

it("names the dialog that did not load and opens it after a retry", async () => {
  vi.spyOn(console, "error").mockImplementation(() => undefined);
  const load = vi.fn<() => Promise<DialogModule>>()
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValue({ default: Dialog });
  render(load);
  await settle();
  expect(document.body.textContent).toContain("Could not load Timezones.");
  button("Retry").click();
  await settle();
  expect(document.body.textContent).toContain("The dialog is open");
});

it("closes when the notice of a failed load is dismissed", async () => {
  vi.spyOn(console, "error").mockImplementation(() => undefined);
  const onClose = vi.fn();
  render(() => Promise.reject(new Error("offline")), onClose);
  await settle();
  const dismiss = [...document.querySelectorAll("button")].at(-1);
  dismiss?.click();
  expect(onClose).toHaveBeenCalledOnce();
});
