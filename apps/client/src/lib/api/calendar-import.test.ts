import { describe, expect, it } from "vitest";
import { mapCalendarFileImport } from "./calendar-import";

const CALENDAR = {
  id: "work", name: "Work", color: "", source: "ics", visible: 1, read_only: 0,
  source_url: "Work.ics", last_synced: null, created_at: "2026-01-01T00:00:00Z", updated_at: "2026-01-01T00:00:00Z",
};
const SUMMARY = { added: 1, updated: 2, skippedOlder: 3, warnings: ["backend"], applied: [{ eventId: "one" }] };

describe("mapCalendarFileImport", () => {
  it("maps the target calendar, its counts, and the warning texts", () => {
    const result = mapCalendarFileImport({
      calendar: CALENDAR, summary: SUMMARY, fileWarnings: [{ code: "missing-uid", message: "No UID" }],
    });
    expect(result.imported?.calendar).toMatchObject({
      id: "work", visible: true, readOnly: false, sourceUrl: "Work.ics", lastSynced: undefined,
    });
    expect(result.imported?.summary).toEqual({
      added: 1, updated: 2, skippedOlder: 3, warnings: ["backend"], changed: true,
    });
    expect(result.fileWarnings).toEqual(["No UID"]);
  });

  it("reports an import that wrote no event as unchanged", () => {
    const result = mapCalendarFileImport({ calendar: CALENDAR, summary: { ...SUMMARY, applied: [] }, fileWarnings: [] });
    expect(result.imported?.summary.changed).toBe(false);
  });

  it("keeps the warnings of a file with nothing to import", () => {
    expect(mapCalendarFileImport({ calendar: null, summary: null, fileWarnings: [{ code: "x", message: "Empty" }] }))
      .toEqual({ imported: null, fileWarnings: ["Empty"] });
  });

  it("rejects a calendar without a summary and malformed counts", () => {
    expect(() => mapCalendarFileImport({ calendar: CALENDAR, summary: null, fileWarnings: [] })).toThrow("both");
    expect(() => mapCalendarFileImport({
      calendar: CALENDAR, summary: { ...SUMMARY, added: -1 }, fileWarnings: [],
    })).toThrow("added");
  });
});
