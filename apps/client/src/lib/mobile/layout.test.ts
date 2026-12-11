import { describe, expect, it } from "vitest";
import {
  mobileBottomBarPanelGeometry,
  mobileCenteredPanelGeometry,
  mobileMusicPlayerPanelHeight,
  mobileTopBarPanelGeometry,
} from "./layout";

describe("mobileMusicPlayerPanelHeight", () => {
  it("keeps the player's chrome around a 16:9 media area", () => {
    expect(mobileMusicPlayerPanelHeight(320)).toBe(132 + 180);
    expect(mobileMusicPlayerPanelHeight(0)).toBe(132);
  });

  it("grows with the panel's width", () => {
    expect(mobileMusicPlayerPanelHeight(640) - mobileMusicPlayerPanelHeight(320)).toBe(180);
  });

  it("leaves the media its share of the height when the playlist is stacked under it", () => {
    const withPlaylist = mobileMusicPlayerPanelHeight(320, true);
    expect(withPlaylist).toBeGreaterThan(mobileMusicPlayerPanelHeight(320));
    expect(180 / (withPlaylist - 132)).toBeCloseTo(0.65);
  });
});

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
