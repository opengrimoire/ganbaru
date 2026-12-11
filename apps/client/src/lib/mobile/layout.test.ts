import { describe, expect, it } from "vitest";
import {
  mobileBottomBarPanelGeometry,
  mobileCenteredPanelGeometry,
  mobileSidePanelGeometry,
  mobileTopBarPanelGeometry,
} from "./layout";

describe("mobileCenteredPanelGeometry", () => {
  it("centers the panel on its trigger when the viewport has room", () => {
    expect(mobileCenteredPanelGeometry({
      anchorLeft: 180,
      anchorWidth: 40,
      desiredWidth: 256,
      viewportLeft: 0,
      viewportWidth: 400,
    })).toEqual({ left: 72, width: 256 });
  });

  it("shifts the panel only enough to remain inside either viewport edge", () => {
    expect(mobileCenteredPanelGeometry({
      anchorLeft: 8,
      anchorWidth: 40,
      desiredWidth: 256,
      viewportLeft: 0,
      viewportWidth: 400,
    }).left).toBe(8);
    expect(mobileCenteredPanelGeometry({
      anchorLeft: 352,
      anchorWidth: 40,
      desiredWidth: 256,
      viewportLeft: 0,
      viewportWidth: 400,
    }).left).toBe(136);
  });

  it("shrinks the panel within narrow safe viewport bounds", () => {
    expect(mobileCenteredPanelGeometry({
      anchorLeft: 90,
      anchorWidth: 40,
      desiredWidth: 256,
      viewportLeft: 12,
      viewportWidth: 196,
    })).toEqual({ left: 20, width: 180 });
  });
});

describe("mobileTopBarPanelGeometry", () => {
  it("places a full-size panel below its trigger when the viewport has room", () => {
    expect(mobileTopBarPanelGeometry({
      anchorLeft: 180,
      anchorWidth: 40,
      anchorBottom: 56,
      desiredWidth: 760,
      desiredHeight: 680,
      viewportLeft: 0,
      viewportWidth: 800,
      viewportTop: 0,
      viewportHeight: 760,
    })).toEqual({ left: 8, width: 760, top: 60, height: 680 });
  });

  it("shrinks a panel to the safe space below its trigger", () => {
    expect(mobileTopBarPanelGeometry({
      anchorLeft: 340,
      anchorWidth: 40,
      anchorBottom: 80,
      desiredWidth: 760,
      desiredHeight: 680,
      viewportLeft: 12,
      viewportWidth: 388,
      viewportTop: 24,
      viewportHeight: 700,
    })).toEqual({ left: 20, width: 372, top: 84, height: 632 });
  });
});

describe("mobileBottomBarPanelGeometry", () => {
  it("rests a panel just above its trigger when the viewport has room", () => {
    expect(mobileBottomBarPanelGeometry({
      anchorLeft: 180,
      anchorWidth: 40,
      anchorTop: 700,
      desiredWidth: 256,
      desiredHeight: 300,
      viewportLeft: 0,
      viewportWidth: 400,
      viewportTop: 0,
      viewportHeight: 760,
    })).toEqual({ left: 72, width: 256, bottom: 696, height: 300 });
  });

  it("caps the height at the safe space above its trigger", () => {
    expect(mobileBottomBarPanelGeometry({
      anchorLeft: 340,
      anchorWidth: 40,
      anchorTop: 300,
      desiredWidth: 760,
      desiredHeight: 680,
      viewportLeft: 12,
      viewportWidth: 388,
      viewportTop: 24,
      viewportHeight: 700,
    })).toEqual({ left: 20, width: 372, bottom: 296, height: 264 });
  });

  it("keeps the panel inside the viewport when the trigger is below it", () => {
    expect(mobileBottomBarPanelGeometry({
      anchorLeft: 0,
      anchorWidth: 40,
      anchorTop: 900,
      desiredWidth: 200,
      desiredHeight: 1000,
      viewportLeft: 0,
      viewportWidth: 400,
      viewportTop: 0,
      viewportHeight: 600,
    })).toEqual({ left: 8, width: 200, bottom: 592, height: 584 });
  });

  it("treats an invalid trigger edge as the viewport bottom", () => {
    expect(mobileBottomBarPanelGeometry({
      anchorLeft: 0,
      anchorWidth: 40,
      anchorTop: Number.NaN,
      desiredWidth: 200,
      desiredHeight: 100,
      viewportLeft: 0,
      viewportWidth: 400,
      viewportTop: 0,
      viewportHeight: 600,
    }).bottom).toBe(588);
  });
});

describe("mobileSidePanelGeometry", () => {
  it("ends the panel just before its trigger and lines up their bottoms when the viewport has room", () => {
    expect(mobileSidePanelGeometry({
      anchorLeft: 288,
      anchorBottom: 620,
      desiredWidth: 240,
      desiredHeight: 300,
      viewportLeft: 0,
      viewportWidth: 360,
      viewportTop: 0,
      viewportHeight: 700,
    })).toEqual({ left: 40, width: 240, bottom: 620, height: 300 });
  });

  it("narrows the panel to the room beside its trigger and caps its height above the trigger's bottom", () => {
    expect(mobileSidePanelGeometry({
      anchorLeft: 200,
      anchorBottom: 300,
      desiredWidth: 240,
      desiredHeight: 680,
      viewportLeft: 0,
      viewportWidth: 280,
      viewportTop: 24,
      viewportHeight: 600,
    })).toEqual({ left: 8, width: 184, bottom: 300, height: 268 });
  });

  it("keeps the panel inside the viewport when the trigger is below it", () => {
    expect(mobileSidePanelGeometry({
      anchorLeft: 300,
      anchorBottom: 900,
      desiredWidth: 200,
      desiredHeight: 1000,
      viewportLeft: 0,
      viewportWidth: 400,
      viewportTop: 0,
      viewportHeight: 600,
    })).toEqual({ left: 92, width: 200, bottom: 592, height: 584 });
  });

  it("treats an invalid trigger left edge as the viewport's right edge", () => {
    expect(mobileSidePanelGeometry({
      anchorLeft: Number.NaN,
      anchorBottom: 500,
      desiredWidth: 200,
      desiredHeight: 100,
      viewportLeft: 0,
      viewportWidth: 400,
      viewportTop: 0,
      viewportHeight: 600,
    })).toEqual({ left: 184, width: 200, bottom: 500, height: 100 });
  });
});
