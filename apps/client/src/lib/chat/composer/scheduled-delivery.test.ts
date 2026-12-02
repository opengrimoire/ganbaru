import { describe, expect, it } from "vitest";
import { chatNextScheduledMessage, chatScheduledNextDelivery, formatChatScheduledInstant } from "./scheduled-delivery";

describe("Chat scheduled delivery", () => {
  it("names the next delivery of a series, preferring a quiet period deferral", () => {
    const scheduledFor = "2026-11-13T07:30:00.000Z";
    expect(chatScheduledNextDelivery({ scheduledFor, recurrence: null })).toBe(scheduledFor);
    const recurrence = {
      rule: { kind: "interval" as const, minutes: 60 },
      timeZone: "Europe/Madrid",
      quietPolicy: "defer" as const,
      nextOccurrenceAt: "2026-11-14T07:30:00.000Z",
      firedCount: 1,
      skippedOccurrences: 0,
      deferredUntil: null,
    };
    expect(chatScheduledNextDelivery({ scheduledFor, recurrence })).toBe(recurrence.nextOccurrenceAt);
    expect(chatScheduledNextDelivery({ scheduledFor, recurrence: { ...recurrence, deferredUntil: "2026-11-14T08:00:00.000Z" } }))
      .toBe("2026-11-14T08:00:00.000Z");
  });

  it("names the first message still waiting, and a failed one only when every message failed", () => {
    const failed = { id: "failed", state: "failed" } as const;
    const waiting = { id: "waiting", state: "scheduled" } as const;
    const sending = { id: "sending", state: "dispatching" } as const;

    expect(chatNextScheduledMessage([failed, waiting, sending])).toBe(waiting);
    expect(chatNextScheduledMessage([failed])).toBe(failed);
    expect(chatNextScheduledMessage([])).toBeNull();
  });

  it("formats a delivery instant in the locale and leaves an unreadable one as it is", () => {
    const instant = "2026-08-04T10:30:00.000Z";
    const expected = new Intl.DateTimeFormat("es", {
      weekday: "short",
      month: "short",
      day: "numeric",
      hour: "numeric",
      minute: "2-digit",
    }).format(new Date(instant));

    expect(formatChatScheduledInstant(instant, "es")).toBe(expected);
    expect(formatChatScheduledInstant("not a time", "en")).toBe("not a time");
  });
});
