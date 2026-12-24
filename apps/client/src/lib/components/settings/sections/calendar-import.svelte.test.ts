import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CalendarImportEntry } from "./calendar-import-flow";
import { createCalendarImport } from "./calendar-import.svelte";

const mocks = vi.hoisted(() => ({
  pick: vi.fn(),
  findOrCreateImported: vi.fn(),
  bulkImport: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.pick }));
vi.mock("$lib/stores/calendars.svelte", () => ({
  getCalendars: () => ({ findOrCreateImported: mocks.findOrCreateImported }),
}));
vi.mock("$lib/stores/calendar.svelte", () => ({ getCalendar: () => ({ bulkImport: mocks.bulkImport }) }));

const EVENT_ENTRY: CalendarImportEntry = {
  name: "Work",
  contents: [
    "BEGIN:VCALENDAR",
    "VERSION:2.0",
    "PRODID:-//Test//Test//EN",
    "BEGIN:VEVENT",
    "UID:one@test",
    "DTSTAMP:20261201T090000Z",
    "DTSTART:20261201T090000Z",
    "DTEND:20261201T100000Z",
    "SUMMARY:Standup",
    "END:VEVENT",
    "END:VCALENDAR",
  ].join("\r\n"),
};

describe("calendar import", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    mocks.findOrCreateImported.mockResolvedValue({ id: "work" });
    mocks.bulkImport.mockResolvedValue({ added: 1, updated: 0, skippedOlder: 0, warnings: [] });
  });

  it("imports the picked file into its calendar and reports the outcome", async () => {
    mocks.pick.mockResolvedValue([EVENT_ENTRY]);
    const onMessage = vi.fn();
    const calendarImport = createCalendarImport(onMessage);

    await expect(calendarImport.start()).resolves.toBe(true);

    expect(mocks.findOrCreateImported).toHaveBeenCalledWith("Work");
    expect(mocks.bulkImport).toHaveBeenCalledOnce();
    expect(onMessage).toHaveBeenCalledOnce();
    expect(calendarImport.busy).toBe(false);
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
    mocks.pick.mockResolvedValue([EVENT_ENTRY]);
    mocks.bulkImport.mockResolvedValue({ added: 1, updated: 0, skippedOlder: 0, warnings: ["diagnostic text"] });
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
