import { describe, expect, it, vi } from "vitest";
import type { ChatQuietState } from "$lib/chat/notifications/gate";
import type { Translate } from "$lib/i18n/translator.svelte";
import {
  LIST_ANNOUNCE_COALESCE_MS,
  announcedRows,
  announcementGroups,
  createListAnnouncer,
  listNotificationText,
  parseListNotificationOpen,
  parseListNotificationTarget,
  stillUnreadRows,
} from "./announcer";
import type { NotificationItem, NotificationSource, NotificationTarget } from "./model";

function item(source: NotificationSource, id: string, target: NotificationTarget = { kind: "contacts" }): NotificationItem {
  return {
    key: `${source}:${id}`,
    source,
    title: `Title ${id}`,
    detail: `Detail ${id}`,
    person: null,
    agent: null,
    project: null,
    atMs: null,
    target,
    keys: [`${source}:${id}`],
  };
}

const t = ((key: string, ...args: unknown[]) => (args.length > 0 ? `${key}(${args.join(",")})` : key)) as Translate;

function harness(initialQuiet: ChatQuietState | null) {
  let quiet = initialQuiet;
  const timers: (() => void)[] = [];
  const deliver = vi.fn<(items: readonly NotificationItem[]) => void>();
  const refreshQuiet = vi.fn();
  const announcer = createListAnnouncer<number>({
    quietState: () => quiet,
    refreshQuiet,
    setTimer: (callback, timeoutMs) => {
      expect(timeoutMs).toBe(LIST_ANNOUNCE_COALESCE_MS);
      return timers.push(callback) - 1;
    },
    clearTimer: (timer) => {
      timers[timer] = () => {};
    },
    deliver,
  });
  return {
    announcer,
    deliver,
    refreshQuiet,
    fire: () => timers.splice(0).forEach((callback) => callback()),
    setQuiet: (next: ChatQuietState | null) => {
      quiet = next;
    },
  };
}

const AWAKE: ChatQuietState = { quiet: false, endsAtMs: null };

describe("createListAnnouncer", () => {
  it("delivers a burst together once it ends", () => {
    const { announcer, deliver, fire, refreshQuiet } = harness(AWAKE);
    announcer.push([item("conflict", "a")]);
    announcer.push([item("conflict", "b")]);
    expect(deliver).not.toHaveBeenCalled();
    expect(refreshQuiet).toHaveBeenCalled();
    fire();
    expect(deliver).toHaveBeenCalledTimes(1);
    expect(deliver.mock.calls[0]?.[0].map((row) => row.key)).toEqual(["conflict:a", "conflict:b"]);
  });

  it("holds rows while quiet or unknown and delivers them when that ends", () => {
    const { announcer, deliver, fire, setQuiet } = harness(null);
    announcer.push([item("backup", "a")]);
    fire();
    expect(deliver).not.toHaveBeenCalled();
    setQuiet({ quiet: true, endsAtMs: 10 });
    announcer.reevaluate();
    expect(deliver).not.toHaveBeenCalled();
    setQuiet(AWAKE);
    announcer.reevaluate();
    expect(deliver).toHaveBeenCalledTimes(1);
  });

  it("does not deliver before the burst ends, even when quiet ends", () => {
    const { announcer, deliver } = harness(AWAKE);
    announcer.push([item("backup", "a")]);
    announcer.reevaluate();
    expect(deliver).not.toHaveBeenCalled();
  });

  it("forgets what waited on reset", () => {
    const { announcer, deliver, fire } = harness(AWAKE);
    announcer.push([item("backup", "a")]);
    announcer.reset();
    fire();
    announcer.reevaluate();
    expect(deliver).not.toHaveBeenCalled();
  });
});

describe("listNotificationText", () => {
  it("uses one row's own text and target", () => {
    const text = listNotificationText(t, [item("conflict", "a", { kind: "settings", section: "data" })], false);
    expect(text).toMatchObject({ title: "Title a", body: "Detail a", target: { kind: "settings", section: "data" }, rowKey: "conflict:a" });
  });

  it("names nobody for a row about another person unless content is allowed", () => {
    const row = item("contactRequest", "a");
    expect(listNotificationText(t, [row], false)).toMatchObject({ title: "notifications.system.hidden", body: "" });
    expect(listNotificationText(t, [row], true)).toMatchObject({ title: "Title a", body: "Detail a" });
  });

  it("counts several rows and opens the list", () => {
    const text = listNotificationText(t, [item("conflict", "a"), item("backup", "b")], true);
    expect(text).toMatchObject({ title: "notifications.system.summary(2)", target: { kind: "list" }, rowKey: null });
  });
});

describe("announcedRows", () => {
  it("drops rows about another person, sync, or app updates while their notifications are off", () => {
    const rows = [item("approval", "a"), item("transfer", "b"), item("contactRequest", "c"), item("conflict", "d"), item("authority", "f"), item("backup", "g"), item("appUpdate", "e")];
    const all = { peopleEnabled: true, includeContent: true, appUpdatesEnabled: true, syncEnabled: true, agentFailuresEnabled: true };
    expect(announcedRows(rows, { ...all, peopleEnabled: false }).map((row) => row.source)).toEqual(["conflict", "authority", "backup", "appUpdate"]);
    expect(announcedRows(rows, { ...all, appUpdatesEnabled: false })).toHaveLength(6);
    expect(announcedRows(rows, { ...all, syncEnabled: false }).map((row) => row.source)).toEqual(["approval", "transfer", "contactRequest", "appUpdate"]);
  });

  it("drops rows about an agent without a model while failures do not notify", () => {
    const rows = [item("agentModel", "a"), item("conflict", "b")];
    const all = { peopleEnabled: true, includeContent: true, appUpdatesEnabled: true, syncEnabled: true, agentFailuresEnabled: true };
    expect(announcedRows(rows, all)).toEqual(rows);
    expect(announcedRows(rows, { ...all, agentFailuresEnabled: false }).map((row) => row.source)).toEqual(["conflict"]);
  });
});

describe("parseListNotificationTarget", () => {
  it("reads every target shape", () => {
    expect(parseListNotificationTarget({ kind: "list" })).toEqual({ kind: "list" });
    expect(parseListNotificationTarget({ kind: "contacts" })).toEqual({ kind: "contacts" });
    expect(parseListNotificationTarget({ kind: "appUpdate" })).toEqual({ kind: "appUpdate" });
    expect(parseListNotificationTarget({ kind: "invitations", invitationId: null })).toEqual({ kind: "invitations", invitationId: null });
    expect(parseListNotificationTarget({ kind: "settings", section: "about" })).toEqual({ kind: "settings", section: "about" });
    expect(parseListNotificationTarget({ kind: "settings", section: "agents" })).toEqual({ kind: "settings", section: "agents" });
  });

  it("rejects unknown kinds and sections", () => {
    expect(() => parseListNotificationTarget({ kind: "chat" })).toThrow();
    expect(() => parseListNotificationTarget({ kind: "settings", section: "contacts" })).toThrow();
    expect(() => parseListNotificationTarget("list")).toThrow();
  });
});

describe("announcementGroups", () => {
  it("gives an app update its own notification", () => {
    const conflict = item("conflict", "a");
    const update = item("appUpdate", "1.2.0", { kind: "appUpdate" });
    const backup = item("backup", "b");
    expect(announcementGroups([conflict, update, backup])).toEqual([[conflict, backup], [update]]);
    expect(announcementGroups([update])).toEqual([[update]]);
    expect(announcementGroups([conflict])).toEqual([[conflict]]);
  });

  it("opens the install from the notification of an app update", () => {
    const update = item("appUpdate", "1.2.0", { kind: "appUpdate" });
    expect(listNotificationText(t, [update], false).target).toEqual({ kind: "appUpdate" });
  });
});

describe("stillUnreadRows", () => {
  it("keeps only held rows still listed and unread, in their current form", () => {
    const current = { ...item("conflict", "a"), title: "Now" };
    const read = item("backup", "b");
    const held = [item("conflict", "a"), read, item("appUpdate", "gone")];
    const rows = stillUnreadRows(held, [current, read], (row) => row !== read);
    expect(rows).toEqual([current]);
  });
});

describe("parseListNotificationOpen", () => {
  it("reads the target and the row an opened notification showed", () => {
    expect(parseListNotificationOpen({ target: { kind: "contacts" }, rowKey: "contact:1" })).toEqual({ target: { kind: "contacts" }, rowKey: "contact:1" });
    expect(parseListNotificationOpen({ target: { kind: "list" }, rowKey: null })).toEqual({ target: { kind: "list" }, rowKey: null });
  });

  it("rejects a bare target or a malformed row key", () => {
    expect(() => parseListNotificationOpen({ kind: "list" })).toThrow();
    expect(() => parseListNotificationOpen({ target: { kind: "list" }, rowKey: 3 })).toThrow();
  });
});
