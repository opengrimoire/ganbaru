import { describe, expect, it } from "vitest";
import { hexToRgb } from "$lib/color/math";
import {
  SIDE_DRAWER_FLING_VELOCITY,
  SIDE_DRAWER_PAGE_SHADE,
  settleSideDrawer,
  sideDrawerClaimsDrag,
  sideDrawerClosedDragSide,
  sideDrawerDirection,
  sideDrawerDragOffset,
  sideDrawerPageShadeColor,
  sideDrawerProgress,
  sideDrawerReleaseVelocity,
} from "./side-drawer";

describe("sideDrawerClaimsDrag", () => {
  it("takes a mostly horizontal drag toward the rest the drawer is not in", () => {
    expect(sideDrawerClaimsDrag(30, 5, "closed")).toBe(true);
    expect(sideDrawerClaimsDrag(-30, 5, "open")).toBe(true);
  });

  it("leaves drags away from the other rest to the view", () => {
    expect(sideDrawerClaimsDrag(-30, 0, "closed")).toBe(false);
    expect(sideDrawerClaimsDrag(30, 0, "open")).toBe(false);
  });

  it("leaves diagonal and vertical drags to scrolling", () => {
    expect(sideDrawerClaimsDrag(20, 20, "closed")).toBe(false);
    expect(sideDrawerClaimsDrag(5, 40, "closed")).toBe(false);
    expect(sideDrawerClaimsDrag(-20, -18, "open")).toBe(false);
  });
});

describe("sideDrawerDragOffset", () => {
  it("follows the finger from where the drag began", () => {
    expect(sideDrawerDragOffset(0, 120, 300)).toBe(120);
    expect(sideDrawerDragOffset(300, -80, 300)).toBe(220);
    expect(sideDrawerDragOffset(150, 40, 300)).toBe(190);
  });

  it("stops at both rests instead of overshooting", () => {
    expect(sideDrawerDragOffset(0, -50, 300)).toBe(0);
    expect(sideDrawerDragOffset(280, 90, 300)).toBe(300);
    expect(sideDrawerDragOffset(0, 50, 0)).toBe(0);
  });
});

describe("sideDrawerReleaseVelocity", () => {
  it("is positive while the finger moves right and negative while it moves left", () => {
    expect(sideDrawerReleaseVelocity([{ x: 0, time: 0 }, { x: 50, time: 50 }])).toBeCloseTo(1);
    expect(sideDrawerReleaseVelocity([{ x: 200, time: 0 }, { x: 150, time: 100 }])).toBeCloseTo(-0.5);
  });

  it("ignores samples older than the velocity window", () => {
    const samples = [{ x: 0, time: 0 }, { x: 10, time: 400 }, { x: 60, time: 450 }];
    expect(sideDrawerReleaseVelocity(samples)).toBeCloseTo(1);
  });

  it("is zero without movement over time", () => {
    expect(sideDrawerReleaseVelocity([])).toBe(0);
    expect(sideDrawerReleaseVelocity([{ x: 40, time: 10 }])).toBe(0);
  });
});

describe("settleSideDrawer", () => {
  it("follows a flick in its direction wherever it was released", () => {
    expect(settleSideDrawer(20, SIDE_DRAWER_FLING_VELOCITY, 300)).toBe("open");
    expect(settleSideDrawer(280, -SIDE_DRAWER_FLING_VELOCITY, 300)).toBe("closed");
  });

  it("settles a slow release at the nearer rest after projecting its motion", () => {
    expect(settleSideDrawer(160, 0, 300)).toBe("open");
    expect(settleSideDrawer(140, 0, 300)).toBe("closed");
    expect(settleSideDrawer(120, 0.2, 300)).toBe("open");
    expect(settleSideDrawer(180, -0.2, 300)).toBe("closed");
  });
});

describe("sideDrawerProgress", () => {
  it("measures how open the drawer is", () => {
    expect(sideDrawerProgress(0, 300)).toBe(0);
    expect(sideDrawerProgress(150, 300)).toBe(0.5);
    expect(sideDrawerProgress(300, 300)).toBe(1);
    expect(sideDrawerProgress(50, 0)).toBe(0);
  });
});

describe("sideDrawerClosedDragSide", () => {
  it("opens the start side on a drag to the right and the end side on a drag to the left", () => {
    expect(sideDrawerClosedDragSide(30, 5)).toBe("start");
    expect(sideDrawerClosedDragSide(-30, -5)).toBe("end");
  });

  it("leaves diagonal and vertical drags to scrolling", () => {
    expect(sideDrawerClosedDragSide(20, 20)).toBeNull();
    expect(sideDrawerClosedDragSide(-5, 40)).toBeNull();
  });
});

describe("sideDrawerDirection", () => {
  it("reveals the start side to the right and the end side to the left", () => {
    expect(sideDrawerDirection("start")).toBe(1);
    expect(sideDrawerDirection("end")).toBe(-1);
  });

  it("mirrors an end side drag into the same reveal math as the start side", () => {
    const direction = sideDrawerDirection("end");
    expect(sideDrawerClaimsDrag(direction * -30, 4, "closed")).toBe(true);
    expect(sideDrawerClaimsDrag(direction * 30, 4, "open")).toBe(true);
    expect(sideDrawerDragOffset(0, direction * -120, 300)).toBe(120);
    const velocity = sideDrawerReleaseVelocity([
      { x: direction * 200, time: 0 },
      { x: direction * 100, time: 50 },
    ]);
    expect(velocity).toBeGreaterThan(SIDE_DRAWER_FLING_VELOCITY);
    expect(settleSideDrawer(140, velocity, 300)).toBe("open");
  });
});

describe("sideDrawerPageShadeColor", () => {
  it.each([
    ["dark", "#1F2023", "#151518"],
    ["light", "#FFFFFF", "#EEEEF1"],
  ])("shades the %s page into the drawer's color", (_theme, page, drawer) => {
    const from = hexToRgb(page);
    const shade = hexToRgb(sideDrawerPageShadeColor(page, drawer));
    const to = hexToRgb(drawer);
    if (!from || !shade || !to) throw new Error("Expected hex colors");
    for (const channel of ["r", "g", "b"] as const) {
      const shaded = from[channel] * (1 - SIDE_DRAWER_PAGE_SHADE) + shade[channel] * SIDE_DRAWER_PAGE_SHADE;
      expect(Math.abs(shaded - to[channel])).toBeLessThan(2);
    }
  });

  it("falls back to black for colors it cannot read", () => {
    expect(sideDrawerPageShadeColor("", "#151518")).toBe("#000000");
  });
});
