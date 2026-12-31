import { afterEach, describe, expect, it } from "vitest";
import { NO_EVENT_PLACE, type EventPlace } from "$lib/calendar/event-place";
import { PALETTE_SIZE } from "$lib/calendar/types";
import {
  EVENT_COLOR_BY_PLACE_CONFIG_KEY,
  avatarEventColor,
  defaultEventColor,
  eventColorPlaceKey,
  parsePersonalEventColor,
  personalEventColor,
  savePersonalEventColor,
  type EventColorOwners,
} from "$lib/projects/event-default-color";
import { NO_PROJECT_EVENT_DEFAULTS_ID } from "$lib/projects/types";
import { getConfigKey, setConfigKey } from "$lib/vault/config";

const PROJECT: EventPlace = { kind: "project", id: "project-a" };
const GROUP: EventPlace = { kind: "group", id: "group-a" };

const owners: EventColorOwners = {
  projectById: (id) => (id === "project-a" ? { color: 4 } : id === "project-plain" ? {} : undefined),
  groupById: (id) => (id === "group-a" ? { color: 11 } : undefined),
};

afterEach(() => {
  setConfigKey(EVENT_COLOR_BY_PLACE_CONFIG_KEY, undefined);
});

describe("personal event color", () => {
  it("keys a place by its project or group id and events without a project by one fixed id", () => {
    expect(eventColorPlaceKey(PROJECT)).toBe("project-a");
    expect(eventColorPlaceKey(GROUP)).toBe("group-a");
    expect(eventColorPlaceKey(NO_EVENT_PLACE)).toBe(NO_PROJECT_EVENT_DEFAULTS_ID);
  });

  it("reads only the slots of the palette from a stored value", () => {
    expect(parsePersonalEventColor(0)).toBe(0);
    expect(parsePersonalEventColor(PALETTE_SIZE - 1)).toBe(PALETTE_SIZE - 1);
    for (const stored of [PALETTE_SIZE, -1, 2.5, Number.NaN, "3", null, undefined, { color: 3 }]) {
      expect(parsePersonalEventColor(stored)).toBeUndefined();
    }
  });

  it("follows the avatar color until the person chooses a color", () => {
    expect(avatarEventColor(owners, PROJECT)).toBe(4);
    expect(defaultEventColor(owners, PROJECT)).toBe(4);
    expect(defaultEventColor(owners, GROUP)).toBe(11);
    expect(defaultEventColor(owners, { kind: "project", id: "project-plain" })).toBeUndefined();
    expect(defaultEventColor(owners, { kind: "project", id: "missing" })).toBeUndefined();
    expect(defaultEventColor(owners, NO_EVENT_PLACE)).toBeUndefined();
  });

  it("keeps the chosen color of each place apart", () => {
    savePersonalEventColor(PROJECT, 9);
    savePersonalEventColor(NO_EVENT_PLACE, 2);

    expect(personalEventColor(PROJECT)).toBe(9);
    expect(defaultEventColor(owners, PROJECT)).toBe(9);
    expect(defaultEventColor(owners, NO_EVENT_PLACE)).toBe(2);
    expect(personalEventColor(GROUP)).toBeUndefined();
    expect(defaultEventColor(owners, GROUP)).toBe(11);
    expect(getConfigKey<unknown>(EVENT_COLOR_BY_PLACE_CONFIG_KEY, undefined)).toEqual({
      "project-a": 9,
      [NO_PROJECT_EVENT_DEFAULTS_ID]: 2,
    });
  });

  it("keeps a chosen color that equals the first slot of the palette", () => {
    savePersonalEventColor(PROJECT, 0);

    expect(defaultEventColor(owners, PROJECT)).toBe(0);
  });

  it("returns to the avatar color once the chosen color is removed", () => {
    savePersonalEventColor(PROJECT, 9);
    savePersonalEventColor(PROJECT, undefined);

    expect(personalEventColor(PROJECT)).toBeUndefined();
    expect(defaultEventColor(owners, PROJECT)).toBe(4);
  });

  it("ignores a stored color that is not a slot of the palette", () => {
    setConfigKey(`${EVENT_COLOR_BY_PLACE_CONFIG_KEY}.project-a`, "9");

    expect(defaultEventColor(owners, PROJECT)).toBe(4);
  });
});
