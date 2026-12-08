// @vitest-environment jsdom

import { describe, expect, it } from "vitest";
import {
  measureNaturalWidth,
  pickRoomierHorizontalAlign,
  pickSelectPopoverGeometry,
  type SelectPopoverRect,
} from "./select-popover-position";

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

describe("pickSelectPopoverGeometry", () => {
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
