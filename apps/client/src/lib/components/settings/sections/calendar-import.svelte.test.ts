import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CalendarFileImport, PickedCalendarFile } from "$lib/api/calendar-import";
import { createCalendarImport } from "./calendar-import.svelte";

const mocks = vi.hoisted(() => ({
  pick: vi.fn(),
  importFile: vi.fn(),
  addImported: vi.fn(),
  showImported: vi.fn(),
}));

vi.mock("$lib/api/calendar-import", () => ({
  pickCalendarFiles: mocks.pick,
  importPickedCalendarFile: mocks.importFile,
}));
vi.mock("$lib/stores/calendars.svelte", () => ({ getCalendars: () => ({ addImported: mocks.addImported }) }));
vi.mock("$lib/stores/calendar.svelte", () => ({ getCalendar: () => ({ showImported: mocks.showImported }) }));

const PICKED: PickedCalendarFile[] = [{ name: "Work" }];

function fileImport(warnings: string[] = []): CalendarFileImport {
  return {
    imported: {
      calendar: { id: "work", name: "Work", color: "", source: "ics", visible: true, readOnly: false },
      summary: { added: 1, updated: 0, skippedOlder: 0, warnings, changed: true },
    },
    fileWarnings: [],
  };
}

describe("calendar import", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    mocks.importFile.mockResolvedValue(fileImport());
  });

  it("imports the picked file into its calendar and reports the outcome", async () => {
    mocks.pick.mockResolvedValue(PICKED);
    const onMessage = vi.fn();
    const calendarImport = createCalendarImport(onMessage);

    await expect(calendarImport.start()).resolves.toBe(true);

    expect(mocks.importFile).toHaveBeenCalledExactlyOnceWith(0);
    expect(mocks.addImported).toHaveBeenCalledWith(expect.objectContaining({ id: "work" }));
    expect(mocks.showImported).toHaveBeenCalledWith(expect.objectContaining({ added: 1 }));
    expect(onMessage).toHaveBeenCalledOnce();
    expect(calendarImport.busy).toBe(false);
  });

  it("adds no calendar for a file with nothing to import and shows its warnings", async () => {
    mocks.pick.mockResolvedValue(PICKED);
    mocks.importFile.mockResolvedValue({ imported: null, fileWarnings: ["No VCALENDAR"] });
    const calendarImport = createCalendarImport(vi.fn());

    await expect(calendarImport.start()).resolves.toBe(false);

    expect(mocks.addImported).not.toHaveBeenCalled();
    expect(mocks.showImported).not.toHaveBeenCalled();
    expect(calendarImport.warnings).toHaveLength(1);
  });

  it("stays silent when the picker is cancelled and ignores a second start while it is open", async () => {
    let cancel: (entries: null) => void = () => undefined;
    mocks.pick.mockReturnValue(new Promise<null>((resolve) => {
      cancel = resolve;
    }));
    const onMessage = vi.fn();
    const calendarImport = createCalendarImport(onMessage);

    const first = calendarImport.start();
    expect(calendarImport.busy).toBe(true);
    await expect(calendarImport.start()).resolves.toBe(false);
    cancel(null);

    await expect(first).resolves.toBe(false);
    expect(mocks.pick).toHaveBeenCalledOnce();
    expect(onMessage).not.toHaveBeenCalled();
    expect(calendarImport.busy).toBe(false);
  });

  it("lists the warnings of the last import until they are cleared", async () => {
    mocks.pick.mockResolvedValue(PICKED);
    mocks.importFile.mockResolvedValue(fileImport(["diagnostic text"]));
    const calendarImport = createCalendarImport(vi.fn());

    await calendarImport.start();
    expect(calendarImport.warnings).toHaveLength(1);
    expect(calendarImport.warnings[0]).not.toContain("diagnostic text");

    calendarImport.clearWarnings();
    expect(calendarImport.warnings).toEqual([]);
  });

  it("reports a failed import and lets another one start", async () => {
    mocks.pick.mockRejectedValue(new Error("unreadable"));
    const onMessage = vi.fn();
    const calendarImport = createCalendarImport(onMessage);

    await expect(calendarImport.start()).resolves.toBe(false);

    expect(onMessage).toHaveBeenCalledOnce();
    expect(calendarImport.busy).toBe(false);
  });
});
