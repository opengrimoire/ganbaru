import { beforeEach, describe, expect, it, vi } from "vitest";

const bus = vi.hoisted(() => ({ handlers: new Set<(event: { payload: unknown }) => void>() }));

vi.mock("@tauri-apps/api/event", () => ({
  emit: vi.fn(async (_event: string, payload: unknown) => {
    for (const handler of bus.handlers) handler({ payload });
  }),
  listen: vi.fn(async (_event: string, handler: (event: { payload: unknown }) => void) => {
    bus.handlers.add(handler);
    return () => { bus.handlers.delete(handler); };
  }),
}));

import {
  breakMusicActionForKey,
  followBreakMusicActions,
  requestBreakMusicAction,
  type BreakScreenKeyPress,
} from "./break-music-keys";

function press(code: string, overrides: Partial<BreakScreenKeyPress> = {}): BreakScreenKeyPress {
  return { code, key: code === "Space" ? " " : code, ctrlKey: false, metaKey: false, shiftKey: false, repeat: false, ...overrides };
}

describe("break screen music keys", () => {
  beforeEach(() => { bus.handlers.clear(); });

  it("pauses with Space and changes the volume with Up and Down", () => {
    expect(breakMusicActionForKey(press("Space"))).toBe("toggle-play");
    expect(breakMusicActionForKey(press("ArrowUp"))).toBe("volume-up");
    expect(breakMusicActionForKey(press("ArrowDown"))).toBe("volume-down");
    expect(breakMusicActionForKey(press("KeyA"))).toBeNull();
  });

  it("leaves shortcuts with modifiers alone", () => {
    expect(breakMusicActionForKey(press("Space", { ctrlKey: true, shiftKey: true }))).toBeNull();
    expect(breakMusicActionForKey(press("ArrowUp", { metaKey: true }))).toBeNull();
  });

  it("keeps changing the volume while a key is held but toggles music once per press", () => {
    expect(breakMusicActionForKey(press("ArrowDown", { repeat: true }))).toBe("volume-down");
    expect(breakMusicActionForKey(press("Space", { repeat: true }))).toBeNull();
  });

  it("applies the actions to the player until it stops listening", async () => {
    const player = { togglePlay: vi.fn(async () => undefined), adjustVolume: vi.fn(async (_delta: number) => undefined) };
    const stop = followBreakMusicActions(player);
    await Promise.resolve();
    requestBreakMusicAction("toggle-play");
    requestBreakMusicAction("volume-up");
    requestBreakMusicAction("volume-down");
    expect(player.togglePlay).toHaveBeenCalledOnce();
    expect(player.adjustVolume.mock.calls).toEqual([[0.05], [-0.05]]);

    stop();
    requestBreakMusicAction("toggle-play");
    expect(player.togglePlay).toHaveBeenCalledOnce();
    expect(bus.handlers.size).toBe(0);
  });
});
