// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import quickNotesScene from "$lib/components/vault/welcome/WelcomeQuickNotesScene.svelte?raw";
import { WELCOME_NO_HOVER, welcomeHoverAt } from "./welcome-hover";

type Box = readonly [left: number, top: number, width: number, height: number];

/** Adds an element with a fixed box in client pixels, since jsdom lays nothing out. */
function part(parent: HTMLElement, box: Box, data: { hover?: string; cover?: boolean } = {}): HTMLElement {
  const element = document.createElement("div");
  if (data.hover) element.dataset.sceneHover = data.hover;
  if (data.cover) element.dataset.sceneCover = "";
  element.getBoundingClientRect = () => new DOMRect(...box);
  parent.append(element);
  return element;
}

afterEach(() => document.body.replaceChildren());

describe("welcomeHoverAt", () => {
  it("hovers a control and its owner together, through the canvas zoom", () => {
    const canvas = part(document.body, [100, 0, 400, 200]);
    const card = part(canvas, [120, 20, 100, 100], { hover: "card" });
    part(card, [130, 90, 20, 20], { hover: "pin" });
    expect(welcomeHoverAt(canvas, 800, { x: 70, y: 190 })).toEqual(["card", "pin"]);
    expect(welcomeHoverAt(canvas, 800, { x: 200, y: 60 })).toEqual(["card"]);
    expect(welcomeHoverAt(canvas, 800, { x: 700, y: 60 })).toBe(WELCOME_NO_HOVER);
  });

  it("hovers inside a modal panel that is a cover after its backdrop, and nothing below either", () => {
    const canvas = part(document.body, [0, 0, 400, 200]);
    part(canvas, [0, 0, 400, 200], { hover: "calendar" });
    part(canvas, [0, 0, 400, 200], { cover: true });
    const panel = part(canvas, [100, 50, 200, 100], { cover: true });
    part(panel, [110, 60, 50, 50], { hover: "card" });
    expect(welcomeHoverAt(canvas, 400, { x: 120, y: 70 })).toEqual(["card"]);
    expect(welcomeHoverAt(canvas, 400, { x: 10, y: 10 })).toBe(WELCOME_NO_HOVER);
    panel.style.visibility = "hidden";
    expect(welcomeHoverAt(canvas, 400, { x: 120, y: 70 })).toBe(WELCOME_NO_HOVER);
  });

  it("draws the Quick notes panel as a cover right after its backdrop", () => {
    expect(quickNotesScene).toMatch(/<div data-scene-cover class="surface-backdrop absolute inset-0"><\/div>\{\/if\}\s*<div\s+data-scene-cover/);
  });
});
