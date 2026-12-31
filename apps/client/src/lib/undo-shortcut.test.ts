// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { activateModalKeyboardLayer, installModalKeyboardRouter } from "./modal-focus";
import { installUndoShortcut, undoShortcut } from "./undo-shortcut";

const cleanups: (() => void)[] = [];

function offerUndo(parent: HTMLElement = document.body): { undo: ReturnType<typeof vi.fn>; withdraw: () => void } {
  const button = document.createElement("button");
  const undo = vi.fn();
  button.addEventListener("click", undo);
  parent.append(button);
  const { destroy } = undoShortcut(button);
  cleanups.push(destroy);
  return { undo, withdraw: destroy };
}

function field(): HTMLInputElement {
  const input = document.createElement("input");
  document.body.append(input);
  return input;
}

function pressUndo(target: Element = document.body, init: KeyboardEventInit = {}): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true, ...init });
  target.dispatchEvent(event);
  return event;
}

describe("undo shortcut", () => {
  beforeEach(() => {
    cleanups.push(installModalKeyboardRouter(window), installUndoShortcut(window));
  });

  afterEach(() => {
    for (const cleanup of cleanups.splice(0).reverse()) cleanup();
    document.body.replaceChildren();
  });

  it("presses the shown Undo button and keeps the key from everything else", () => {
    const { undo } = offerUndo();
    const behind = vi.fn();
    window.addEventListener("keydown", behind, true);
    cleanups.push(() => window.removeEventListener("keydown", behind, true));

    expect(pressUndo().defaultPrevented).toBe(true);
    expect(undo).toHaveBeenCalledOnce();
    expect(behind).not.toHaveBeenCalled();
  });

  it("leaves the key alone when no Undo button shows", () => {
    const { undo, withdraw } = offerUndo();
    withdraw();

    expect(pressUndo().defaultPrevented).toBe(false);
    expect(undo).not.toHaveBeenCalled();
  });

  it("ignores redo and other keys", () => {
    const { undo } = offerUndo();
    pressUndo(document.body, { shiftKey: true });
    pressUndo(document.body, { key: "y" });
    pressUndo(document.body, { ctrlKey: false });

    expect(undo).not.toHaveBeenCalled();
  });

  it("works from a text field until its text changes", () => {
    const input = field();
    const { undo } = offerUndo();
    pressUndo(input);
    expect(undo).toHaveBeenCalledOnce();

    input.dispatchEvent(new InputEvent("beforeinput", { bubbles: true, cancelable: true }));
    expect(pressUndo(input).defaultPrevented).toBe(false);
    expect(undo).toHaveBeenCalledOnce();

    pressUndo();
    expect(undo).toHaveBeenCalledTimes(2);
  });

  it("undoes the change that came after the typing", () => {
    const input = field();
    input.dispatchEvent(new InputEvent("input", { bubbles: true }));
    const { undo } = offerUndo();
    pressUndo(input);

    expect(undo).toHaveBeenCalledOnce();
  });

  it("swallows the repeats of a held key so one press undoes one thing", () => {
    const { undo, withdraw } = offerUndo();
    pressUndo();
    withdraw();

    expect(pressUndo(document.body, { repeat: true }).defaultPrevented).toBe(true);
    expect(undo).toHaveBeenCalledOnce();
    expect(pressUndo().defaultPrevented).toBe(false);
  });

  it("presses the newest button that is not behind a dialog", () => {
    const first = offerUndo();
    const covered = document.createElement("div");
    document.body.append(covered);
    const second = offerUndo(covered);
    pressUndo();
    expect(second.undo).toHaveBeenCalledOnce();
    expect(first.undo).not.toHaveBeenCalled();

    covered.setAttribute("inert", "");
    pressUndo();
    expect(second.undo).toHaveBeenCalledOnce();
    expect(first.undo).toHaveBeenCalledOnce();
  });

  it("leaves the keyboard to an open modal", () => {
    const { undo } = offerUndo();
    cleanups.push(activateModalKeyboardLayer(() => undefined));
    pressUndo();

    expect(undo).not.toHaveBeenCalled();
  });
});
