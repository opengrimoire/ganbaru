// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DeliveredScope } from "$lib/api/collaboration";
import { SyncCompanionError, type SyncCompanionStep, type SyncCompanionView, type SyncServerView } from "$lib/api/sync";
import SyncServer from "./SyncServer.svelte";

const api = vi.hoisted(() => ({
  getSyncServerStatus: vi.fn<() => Promise<SyncServerView | null>>(),
  turnOffSyncCompanion: vi.fn<() => Promise<SyncCompanionStep>>(),
  listDeliveredScopes: vi.fn<() => Promise<DeliveredScope[]>>(),
}));

vi.mock("$lib/api/sync", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/sync")>()),
  getSyncServerStatus: api.getSyncServerStatus,
  turnOffSyncCompanion: api.turnOffSyncCompanion,
}));
vi.mock("$lib/api/collaboration", () => ({ listDeliveredScopes: api.listDeliveredScopes }));

const WORKING: SyncCompanionView = {
  endpoints: ["home.example.com:43824"],
  probe: { protocolVersion: 1, compatible: true, problem: null },
  reason: null,
};

function fullCopy(companion: SyncCompanionView | null, canManage = true): SyncServerView {
  return { mode: "anchor", endpoints: ["192.168.1.20:43823"], certificateFingerprint: "ab12", canManage, probe: null, companion };
}

async function settle(): Promise<void> {
  for (let round = 0; round < 20; round += 1) {
    await Promise.resolve();
    flushSync();
  }
}

describe("a full copy that delivers to other people", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;
  const changed = vi.fn<(message: string) => void>();

  beforeEach(() => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    api.getSyncServerStatus.mockReset().mockResolvedValue(fullCopy(WORKING));
    api.turnOffSyncCompanion.mockReset().mockResolvedValue("done");
    api.listDeliveredScopes.mockReset().mockResolvedValue([]);
    changed.mockReset();
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
    vi.restoreAllMocks();
  });

  async function show(variant: "row" | "inline", canManage = true): Promise<void> {
    component = mount(SyncServer, { target, props: { buttonClass: "", canManage, variant, onChanged: changed } });
    await settle();
  }

  function button(label: string): HTMLButtonElement | null {
    return [...document.querySelectorAll<HTMLButtonElement>("button")].findLast((entry) => entry.textContent?.trim() === label) ?? null;
  }

  /** Presses the last button of the open question, which confirms it. */
  function confirm(): void {
    [...document.querySelectorAll<HTMLButtonElement>(".confirm-dialog button")].at(-1)?.click();
  }

  it("says on its row whether it delivers", async () => {
    await show("row");
    expect(target.textContent).toContain("Server with a full copy, delivers to other people");
    if (component) await unmount(component);
    api.getSyncServerStatus.mockResolvedValue(fullCopy({ ...WORKING, probe: { protocolVersion: null, compatible: false, problem: "unreachable" }, reason: "noSpace" }));
    await show("row");
    expect(target.textContent).toContain("Server with a full copy, not delivering to other people");
  });

  it("names the shared items it stops, then turns the delivery off", async () => {
    api.listDeliveredScopes.mockResolvedValue([
      { kind: "project", rootKey: "p1", title: "Garden" },
      { kind: "chat_channel", rootKey: "c1", title: null },
    ]);
    await show("inline");
    button("Stop delivering to other people")?.click();
    await settle();
    expect(document.body.textContent).toContain("stop getting changes to Garden and Shared channel");
    expect(api.turnOffSyncCompanion).not.toHaveBeenCalled();
    api.getSyncServerStatus.mockResolvedValue(fullCopy(null));
    confirm();
    await settle();
    expect(api.turnOffSyncCompanion).toHaveBeenCalledTimes(1);
    expect(target.textContent).toContain("The server stopped delivering to other people");
    expect(button("Stop delivering to other people")).toBeNull();
    expect(changed).toHaveBeenCalledTimes(1);
  });

  it("says when the main device has not confirmed it, and shows a refusal in place", async () => {
    api.turnOffSyncCompanion.mockResolvedValueOnce("waitingForAnchor").mockRejectedValueOnce(new SyncCompanionError("notAdmin"));
    await show("inline");
    button("Stop delivering to other people")?.click();
    await settle();
    expect(document.body.textContent).toContain("Invitations from people on other networks stop arriving");
    confirm();
    await settle();
    expect(target.textContent).toContain("The main device has not confirmed this yet");
    button("Stop delivering to other people")?.click();
    await settle();
    confirm();
    await settle();
    expect(target.textContent).toContain("Only an admin computer can add or remove the server");
  });

  it("names the shared items before the whole server is removed", async () => {
    api.listDeliveredScopes.mockResolvedValue([{ kind: "notes_page", rootKey: "n1", title: "Recipes" }]);
    await show("inline");
    button("Remove server")?.click();
    await settle();
    expect(document.body.textContent).toContain("People on other networks also stop getting changes to Recipes");
  });

  it("shows the state without the actions where the server cannot be managed", async () => {
    api.getSyncServerStatus.mockResolvedValue(fullCopy(WORKING, false));
    await show("inline", false);
    expect(target.textContent).toContain("Delivers to other people at home.example.com:43824");
    expect(button("Stop delivering to other people")).toBeNull();
    expect(button("Remove server")).toBeNull();
  });
});
