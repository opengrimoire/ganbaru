import { describe, expect, it } from "vitest";
import { centeredSoundscapePanelLeft } from "./popover-position";

const WINDOW = { left: 0, right: 800 };

describe("soundscape player panel placement", () => {
  it("centers over the trigger when there is room", () => {
    expect(centeredSoundscapePanelLeft(400, 36, 304, WINDOW)).toBe(266);
  });

  it("keeps the panel inside either viewport edge", () => {
    expect(centeredSoundscapePanelLeft(8, 36, 304, WINDOW)).toBe(8);
    expect(centeredSoundscapePanelLeft(760, 36, 304, WINDOW)).toBe(488);
  });

  it("keeps the panel inside the pane that holds the player", () => {
    const pane = { left: 400, right: 800 };
    expect(centeredSoundscapePanelLeft(410, 36, 304, pane)).toBe(408);
    expect(centeredSoundscapePanelLeft(760, 36, 304, pane)).toBe(488);
  });
});
