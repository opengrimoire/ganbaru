import { afterEach, describe, expect, it } from "vitest";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { forgetCalendarViews, recallCalendarView, rememberCalendarView } from "./view-memory";

const saturday = new Date(2026, 11, 12, 10, 0);
const tuesday = new Date(2026, 11, 15, 9, 30);

describe("Calendar view memory", () => {
  afterEach(() => {
    forgetCalendarViews();
    setActiveVaultIdentity(null);
  });

  it("opens a first Calendar with nothing remembered", () => {
    setActiveVaultIdentity("vault-a");
    expect(recallCalendarView("primary", tuesday)).toBeNull();
  });

  it("brings a rebuilt Calendar back to its date, view, and timeline scroll", () => {
    setActiveVaultIdentity("vault-a");
    rememberCalendarView("primary", {
      anchorDate: saturday,
      viewMode: "month",
      dayHeaderReturnMode: "month",
      scrollMinute: 615,
    }, tuesday);

    const place = recallCalendarView("primary", tuesday);
    expect(place?.anchorDate.getTime()).toBe(saturday.getTime());
    expect(place).toMatchObject({ viewMode: "month", dayHeaderReturnMode: "month", scrollMinute: 615 });
    expect(recallCalendarView("secondary", tuesday)).toBeNull();
  });

  it("moves an anchor that was on today to the day the Calendar is rebuilt", () => {
    setActiveVaultIdentity("vault-a");
    rememberCalendarView("primary", {
      anchorDate: saturday,
      viewMode: "week",
      dayHeaderReturnMode: "week",
      scrollMinute: 480,
    }, saturday);

    const place = recallCalendarView("primary", tuesday);
    expect(place?.anchorDate.getTime()).toBe(tuesday.getTime());
    expect(place?.scrollMinute).toBe(480);
  });

  it("keeps a remembered place away from another vault", () => {
    setActiveVaultIdentity("vault-a");
    rememberCalendarView("primary", {
      anchorDate: saturday,
      viewMode: "day",
      dayHeaderReturnMode: "week",
      scrollMinute: 60,
    }, tuesday);

    setActiveVaultIdentity("vault-b");
    expect(recallCalendarView("primary", tuesday)).toBeNull();
  });

  it("does not share the saved date with the view that changes it later", () => {
    setActiveVaultIdentity("vault-a");
    const anchorDate = new Date(saturday);
    rememberCalendarView("primary", { anchorDate, viewMode: "week", dayHeaderReturnMode: "week", scrollMinute: 0 }, tuesday);
    anchorDate.setDate(anchorDate.getDate() + 7);

    expect(recallCalendarView("primary", tuesday)?.anchorDate.getTime()).toBe(saturday.getTime());
  });
});
