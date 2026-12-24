import { describe, expect, it } from "vitest";
import { NO_ROW_EDITOR, reconcileRowEditor, rowEditorFor, withRowEditor } from "./row-editor";

describe("row editor", () => {
  it("shows the open menu only to the row that owns it", () => {
    const state = withRowEditor("member:a", { kind: "menu" });
    expect(rowEditorFor(state, "member:a")).toEqual({ kind: "menu" });
    expect(rowEditorFor(state, "member:b")).toEqual({ kind: "none" });
  });

  it("replaces another row's menu when a row opens its own", () => {
    const second = withRowEditor("member:b", { kind: "menu" });
    expect(rowEditorFor(second, "member:a")).toEqual({ kind: "none" });
    expect(rowEditorFor(second, "member:b")).toEqual({ kind: "menu" });
  });

  it("closes when the row leaves the list and keeps it otherwise", () => {
    const state = withRowEditor("member:a", { kind: "menu" });
    expect(reconcileRowEditor(state, new Set(["member:a"]))).toBe(state);
    expect(reconcileRowEditor(state, new Set(["member:b"]))).toEqual(NO_ROW_EDITOR);
    expect(reconcileRowEditor(NO_ROW_EDITOR, new Set())).toBe(NO_ROW_EDITOR);
  });

  it("closes when the row asks for nothing", () => {
    expect(withRowEditor("member:a", { kind: "none" })).toEqual(NO_ROW_EDITOR);
  });
});
