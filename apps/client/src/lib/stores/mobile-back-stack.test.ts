import { describe, expect, it } from "vitest";
import { getMobileBackStack } from "./mobile-back-stack.svelte";

describe("mobile Back stack", () => {
  it("consumes the most recently activated layer first", () => {
    const stack = getMobileBackStack(() => true);
    const handled: string[] = [];
    const removeDetail = stack.activate({
      handle: () => handled.push("detail"),
    });
    const removePicker = stack.activate({
      handle: () => handled.push("picker"),
    });

    expect(stack.hasActiveLayer).toBe(true);
    expect(stack.consume()).toBe(true);
    expect(handled).toEqual(["picker"]);

    removePicker();
    expect(stack.consume()).toBe(true);
    expect(handled).toEqual(["picker", "detail"]);

    removeDetail();
    expect(stack.hasActiveLayer).toBe(false);
    expect(stack.consume()).toBe(false);
  });

  it("allows cleanup to run more than once", () => {
    const stack = getMobileBackStack(() => true);
    const remove = stack.activate({ handle: () => undefined });

    remove();
    remove();

    expect(stack.hasActiveLayer).toBe(false);
  });

  it("moves a reactivated layer to the top", () => {
    const stack = getMobileBackStack(() => true);
    const handled: string[] = [];
    const removeDetail = stack.activate({
      handle: () => handled.push("detail"),
    });
    const removePicker = stack.activate({
      handle: () => handled.push("picker-old"),
    });
    removePicker();
    const removeReopenedPicker = stack.activate({
      handle: () => handled.push("picker-new"),
    });

    expect(stack.consume()).toBe(true);
    expect(handled).toEqual(["picker-new"]);

    removeReopenedPicker();
    removeDetail();
  });

  it("keeps the top layer active when a lower layer is removed", () => {
    const stack = getMobileBackStack(() => true);
    const handled: string[] = [];
    const removeDetail = stack.activate({
      handle: () => handled.push("detail"),
    });
    const removePicker = stack.activate({
      handle: () => handled.push("picker"),
    });

    removeDetail();
    expect(stack.consume()).toBe(true);
    expect(handled).toEqual(["picker"]);

    removePicker();
  });
});

describe("mobile Back stack in hidden places", () => {
  it("skips layers of a hidden place and keeps them for when it shows again", () => {
    let placeShown = true;
    const place = getMobileBackStack(() => placeShown);
    const shell = getMobileBackStack(() => true);
    const handled: string[] = [];
    const removeTaskDetail = place.activate({ handle: () => handled.push("task detail") });

    placeShown = false;
    expect(shell.hasActiveLayer).toBe(false);
    expect(shell.consume()).toBe(false);
    expect(handled).toEqual([]);

    placeShown = true;
    expect(shell.hasActiveLayer).toBe(true);
    expect(shell.consume()).toBe(true);
    expect(handled).toEqual(["task detail"]);

    removeTaskDetail();
  });

  it("closes the shown layer below a hidden one", () => {
    let placeShown = true;
    const place = getMobileBackStack(() => placeShown);
    const shell = getMobileBackStack(() => true);
    const handled: string[] = [];
    const removeShellPage = shell.activate({ handle: () => handled.push("shell page") });
    const removeFinder = place.activate({ handle: () => handled.push("finder") });

    placeShown = false;
    expect(shell.consume()).toBe(true);
    expect(handled).toEqual(["shell page"]);

    removeFinder();
    removeShellPage();
  });
});
