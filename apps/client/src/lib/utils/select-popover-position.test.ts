// @vitest-environment jsdom

import { describe, expect, it } from "vitest";
import {
  measureNaturalWidth,
  pickBesidePanelPosition,
  pickFixedPopoverTop,
  pickMenuPosition,
  pickRoomierHorizontalAlign,
  pickSelectPopoverGeometry,
  type SelectPopoverRect,
} from "./select-popover-position";

describe("pickBesidePanelPosition", () => {
  const viewport = { width: 1000, height: 600 };
  const panel = { width: 200, height: 250 };

  it("opens on the right, level with the row that opened it", () => {
    expect(pickBesidePanelPosition({ top: 100, right: 400, bottom: 300, left: 160 }, 260, panel, viewport))
      .toEqual({ left: 404, top: 260 });
  });

  it("opens on the left when the right has no room, and moves up to stay on screen", () => {
    expect(pickBesidePanelPosition({ top: 300, right: 900, bottom: 580, left: 660 }, 550, panel, viewport))
      .toEqual({ left: 456, top: 342 });
  });

  it("opens below or above the host when neither side has room", () => {
    const narrow = { width: 300, height: 600 };
    expect(pickBesidePanelPosition({ top: 20, right: 270, bottom: 200, left: 30 }, 170, panel, narrow))
      .toEqual({ left: 30, top: 204 });
    expect(pickBesidePanelPosition({ top: 300, right: 290, bottom: 590, left: 150 }, 560, panel, narrow))
      .toEqual({ left: 92, top: 46 });
  });
});

describe("pickMenuPosition", () => {
  const rect = (left: number, top: number, width: number, height: number): SelectPopoverRect =>
    ({ left, top, width, height, right: left + width, bottom: top + height });
  const menu = { width: 220, height: 400 };

  it("opens beside the list its control sits in, moved up to stay on screen", () => {
    expect(pickMenuPosition(rect(350, 500, 28, 28), menu, { width: 1000, height: 700 }, { left: 160, right: 380 }))
      .toEqual({ left: 384, top: 292, maxHeight: 684 });
    expect(pickMenuPosition(rect(950, 100, 28, 28), menu, { width: 1000, height: 700 }, { left: 760, right: 980 }))
      .toEqual({ left: 536, top: 100, maxHeight: 684 });
  });

  it("opens below its control when there is no list, or above when only that side fits", () => {
    expect(pickMenuPosition(rect(100, 40, 60, 28), menu, { width: 1000, height: 700 }))
      .toMatchObject({ left: 100, top: 72 });
    expect(pickMenuPosition(rect(100, 600, 60, 28), menu, { width: 1000, height: 700 }))
      .toMatchObject({ left: 100, top: 196 });
  });

  it("never covers its control in short or narrow windows", () => {
    for (const viewport of [{ width: 280, height: 180 }, { width: 400, height: 300 }, { width: 700, height: 420 }]) {
      for (let y = 8; y + 28 <= viewport.height - 8; y += 10) {
        for (const host of [null, { left: 20, right: 240 }]) {
          const control = rect(200, y, 28, 28);
          const { left, top, maxHeight } = pickMenuPosition(control, menu, viewport, host);
          const bottom = top + Math.min(menu.height, maxHeight);
          expect(bottom).toBeLessThanOrEqual(viewport.height - 8);
          const apart = left >= control.right || left + menu.width <= control.left || top >= control.bottom || bottom <= control.top;
          expect(apart).toBe(true);
        }
      }
    }
  });
});

const boundary: SelectPopoverRect = {
  top: 100,
  right: 500,
  bottom: 500,
  left: 100,
  width: 400,
  height: 400,
};

function trigger(overrides: Partial<SelectPopoverRect> = {}): SelectPopoverRect {
  return {
    top: 200,
    right: 320,
    bottom: 228,
    left: 200,
    width: 120,
    height: 28,
    ...overrides,
  };
}

describe("pickFixedPopoverTop", () => {
  const middle = { top: 400, bottom: 430 };

  it("opens on the preferred side when both sides fit", () => {
    expect(pickFixedPopoverTop(middle, 200, 800, "above")).toBe(196);
    expect(pickFixedPopoverTop(middle, 200, 800, "below")).toBe(434);
  });

  it("opens on the other side when only that one fits", () => {
    expect(pickFixedPopoverTop({ top: 100, bottom: 130 }, 200, 800, "above")).toBe(134);
    expect(pickFixedPopoverTop({ top: 700, bottom: 730 }, 200, 800, "below")).toBe(496);
  });

  it("stays on screen when neither side fits", () => {
    expect(pickFixedPopoverTop(middle, 600, 800, "above")).toBe(8);
    expect(pickFixedPopoverTop(middle, 600, 800, "below")).toBe(8);
  });
});

describe("pickSelectPopoverGeometry", () => {
  it("opens on a preferred upper side while it fits and below when only that side does", () => {
    const geometry = (top: number) => pickSelectPopoverGeometry({
      triggerRect: trigger({ top, bottom: top + 28 }),
      boundaryRect: boundary,
      contentHeight: 120,
      preferredSide: "above",
    });
    expect(geometry(280)).toMatchObject({ placement: "above", top: 154 });
    expect(geometry(130)).toMatchObject({ placement: "below", top: 164 });
  });

  it("places the dropdown below the trigger when it fits", () => {
    expect(
      pickSelectPopoverGeometry({
        triggerRect: trigger(),
        boundaryRect: boundary,
        contentHeight: 160,
      }),
    ).toMatchObject({
      top: 234,
      left: 200,
      maxHeight: 258,
      placement: "below",
    });
  });

  it("opens above without overlapping the trigger when below is cramped", () => {
    const result = pickSelectPopoverGeometry({
      triggerRect: trigger({ top: 430, bottom: 458 }),
      boundaryRect: boundary,
      contentHeight: 160,
    });

    expect(result.placement).toBe("above");
    expect(result.top + Math.min(160, result.maxHeight)).toBeLessThanOrEqual(424);
  });

  it("caps a long dropdown to the available settings height", () => {
    const result = pickSelectPopoverGeometry({
      triggerRect: trigger(),
      boundaryRect: boundary,
      contentHeight: 700,
    });

    expect(result.placement).toBe("below");
    expect(result.top + result.maxHeight).toBeLessThanOrEqual(boundary.bottom - 8);
  });

  it("keeps the dropdown inside the right edge of the settings boundary", () => {
    const result = pickSelectPopoverGeometry({
      triggerRect: trigger({ left: 440, right: 560, width: 120 }),
      boundaryRect: boundary,
      contentHeight: 100,
    });

    expect(result.left + result.maxWidth).toBeLessThanOrEqual(boundary.right - 8);
    expect(result.minWidth).toBe(120);
  });

  it("shrinks the minimum width when the boundary is narrower than the trigger", () => {
    const result = pickSelectPopoverGeometry({
      triggerRect: trigger({ left: 120, right: 620, width: 500 }),
      boundaryRect: boundary,
      contentHeight: 100,
    });

    expect(result.minWidth).toBe(384);
    expect(result.maxWidth).toBe(384);
  });

  it("shifts a start dropdown left to keep its content width near the boundary edge", () => {
    const result = pickSelectPopoverGeometry({
      triggerRect: trigger({ left: 460, right: 488, width: 28 }),
      boundaryRect: boundary,
      contentHeight: 100,
      contentWidth: 224,
    });

    expect(result.left).toBe(268);
    expect(result.maxWidth).toBe(224);
  });

  it("aligns an end dropdown to the trigger right edge when content is wider", () => {
    const result = pickSelectPopoverGeometry({
      triggerRect: trigger({ left: 300, right: 420, width: 120 }),
      boundaryRect: boundary,
      contentHeight: 100,
      contentWidth: 260,
      horizontalAlign: "end",
    });

    expect(result.left).toBe(160);
    expect(result.width).toBe(260);
    expect(result.left + (result.width ?? 0)).toBe(420);
    expect(result.minWidth).toBe(120);
  });

  it("keeps an end dropdown inside the settings boundary when content is too wide", () => {
    const result = pickSelectPopoverGeometry({
      triggerRect: trigger({ left: 300, right: 420, width: 120 }),
      boundaryRect: boundary,
      contentHeight: 100,
      contentWidth: 700,
      horizontalAlign: "end",
    });

    expect(result.left).toBe(108);
    expect(result.width).toBe(384);
    expect(result.left + (result.width ?? 0)).toBe(boundary.right - 8);
  });
});

describe("pickRoomierHorizontalAlign", () => {
  it("grows toward the right when the trigger sits in the left part of the boundary", () => {
    expect(pickRoomierHorizontalAlign({ left: 120, right: 240 }, 100, 500)).toBe("start");
  });

  it("grows toward the left when the trigger sits near the right edge of the boundary", () => {
    expect(pickRoomierHorizontalAlign({ left: 320, right: 480 }, 100, 500)).toBe("end");
  });

  it("keeps the start edge when both sides have the same room", () => {
    expect(pickRoomierHorizontalAlign({ left: 250, right: 350 }, 100, 500)).toBe("start");
  });
});

describe("measureNaturalWidth", () => {
  /** A popover whose rendered box follows its inline width, the way a browser lays out an end-aligned menu. */
  function popover(naturalWidth: number): HTMLElement {
    const element = document.createElement("div");
    element.getBoundingClientRect = () => {
      const width = element.style.width === "max-content" ? naturalWidth : Number.parseFloat(element.style.width);
      return new DOMRect(0, 0, width, 40);
    };
    return element;
  }

  it("reads the content width however narrow the popover was last made", () => {
    const element = popover(180);
    element.style.width = "150px";
    element.style.minWidth = "120px";
    element.style.maxWidth = "150px";

    expect(measureNaturalWidth(element)).toBe(180);
    expect(measureNaturalWidth(element)).toBe(180);
  });

  it("keeps an end-aligned popover the same width across repeated recomputes", () => {
    const element = popover(180);
    const widths: number[] = [];
    for (let pass = 0; pass < 5; pass += 1) {
      const geometry = pickSelectPopoverGeometry({
        triggerRect: trigger(),
        boundaryRect: boundary,
        contentHeight: 80,
        contentWidth: measureNaturalWidth(element),
        horizontalAlign: "end",
      });
      element.style.width = `${geometry.width}px`;
      element.style.maxWidth = `${geometry.maxWidth}px`;
      widths.push(geometry.width ?? 0);
    }
    expect(widths).toEqual([180, 180, 180, 180, 180]);
  });

  it("restores the inline sizing it changed while measuring", () => {
    const element = popover(90);
    element.style.width = "120px";
    element.style.minWidth = "100px";
    element.style.maxWidth = "140px";

    measureNaturalWidth(element);

    expect(element.style.width).toBe("120px");
    expect(element.style.minWidth).toBe("100px");
    expect(element.style.maxWidth).toBe("140px");
  });
});
