import { describe, expect, it } from "vitest";
import type { Contact } from "$lib/api/contacts";
import {
  CONTACT_CARD_MATRIX_SIZE,
  CONTACT_CARD_PLACEHOLDER_LENGTH,
  CONTACT_PARTICIPANT,
  GRANTABLE_ACCESS_LEVELS,
  capabilitiesForLevel,
  levelForCapabilities,
  participantGroup,
  readGrantableLevel,
  contactCardPlaceholderCode,
  placeholderCardMatrix,
} from "./model";

function contact(name: string, fullName: string | null = null): Contact {
  return {
    id: `person:${name}`,
    publicKey: `key-${name}`,
    displayName: name,
    fullName,
    color: 1,
    state: "active",
    inviteTrust: "not_allowed",
    inviteTrustExpiresAt: null,
    messageTrust: "not_allowed",
    messageTrustExpiresAt: null,
    acceptedAt: null,
    blockedAt: null,
    revision: 1,
    createdAt: "2026-10-01T00:00:00.000Z",
    updatedAt: "2026-10-01T00:00:00.000Z",
  };
}

describe("participantGroup", () => {
  const ada = contact("Ada");
  const grace = contact("Grace");
  const none: ReadonlySet<string> = new Set();

  function group(entries: readonly Contact[], members = none, selected = none, query = "") {
    return participantGroup(entries, CONTACT_PARTICIPANT, members, selected, query);
  }

  it("offers every contact, in order, for a blank search", () => {
    expect(group([ada, grace], none, none, "  ")).toEqual({ status: "listed", matching: [ada, grace], selected: [] });
  });

  it("matches part of a name in any letter case", () => {
    expect(group([ada, grace], none, none, " RAC ").matching).toEqual([grace]);
  });

  it("matches the full name a contact shares", () => {
    const bee = contact("Bee", "Beatriz Ruiz");
    expect(group([ada, bee], none, none, "ruiz").matching).toEqual([bee]);
  });

  it("says why nobody is offered", () => {
    expect(group([]).status).toBe("empty");
    expect(group([], none, none, "ada").status).toBe("empty");
    expect(group([ada], new Set(["key-Ada"])).status).toBe("allAdded");
    expect(group([ada], new Set(["key-Ada"]), none, "x").status).toBe("allAdded");
    expect(group([ada], none, none, "x").status).toBe("noMatches");
  });

  it("keeps a selected contact that the search hides", () => {
    expect(group([ada, grace], none, new Set(["key-Ada"]), "grace")).toEqual({
      status: "listed",
      matching: [grace],
      selected: [ada],
    });
  });

  it("drops a selected contact that became a member or is no longer listed", () => {
    const selected = new Set(["key-Ada", "key-Grace"]);
    expect(group([ada, grace], new Set(["key-Ada"]), selected).selected).toEqual([grace]);
    expect(group([ada], none, selected).selected).toEqual([ada]);
  });

  it("identifies a contact by its person key, so equal names stay separate", () => {
    const namesake: Contact = { ...ada, id: "person:other", publicKey: "key-other" };
    expect(group([ada, namesake], none, new Set(["key-other"])).selected).toEqual([namesake]);
    expect(group([ada], none, new Set([ada.id])).selected).toEqual([]);
  });
});

describe("access ladder", () => {
  it("grants nested capability sets from view to full access", () => {
    const sizes = GRANTABLE_ACCESS_LEVELS.map((level) => capabilitiesForLevel(level).length);
    expect(sizes).toEqual([0, 1, 3, 7]);
    for (let index = 1; index < GRANTABLE_ACCESS_LEVELS.length; index += 1) {
      const wider = new Set(capabilitiesForLevel(GRANTABLE_ACCESS_LEVELS[index]));
      for (const capability of capabilitiesForLevel(GRANTABLE_ACCESS_LEVELS[index - 1])) {
        expect(wider.has(capability)).toBe(true);
      }
    }
  });

  it("gives the owner every capability", () => {
    expect(capabilitiesForLevel("owner")).toEqual(capabilitiesForLevel("full_access"));
  });

  it("maps each preset back to its level regardless of order", () => {
    for (const level of GRANTABLE_ACCESS_LEVELS) {
      expect(levelForCapabilities(capabilitiesForLevel(level).reverse())).toBe(level);
    }
  });

  it("treats a set that matches no preset as custom", () => {
    expect(levelForCapabilities(["comment", "invite"])).toBeNull();
    expect(levelForCapabilities(["edit_notes"])).toBeNull();
  });

  it("reads only grantable levels from text", () => {
    expect(readGrantableLevel("can_edit")).toBe("can_edit");
    expect(readGrantableLevel("owner")).toBeNull();
    expect(readGrantableLevel("admin")).toBeNull();
  });
});

describe("contactCardPlaceholderCode", () => {
  it("is stable base64url text without the real code prefix", () => {
    const placeholder = contactCardPlaceholderCode();
    expect(placeholder).toMatch(/^[A-Za-z0-9_-]+$/);
    expect(placeholder).toHaveLength(CONTACT_CARD_PLACEHOLDER_LENGTH);
    expect(placeholder.startsWith("GANB-")).toBe(false);
    expect(placeholder).toBe(contactCardPlaceholderCode());
  });

  it("mixes letter cases and digits like a real code", () => {
    const placeholder = contactCardPlaceholderCode();
    expect(placeholder).toMatch(/[A-Z]/);
    expect(placeholder).toMatch(/[a-z]/);
    expect(placeholder).toMatch(/[0-9]/);
  });
});

describe("placeholderCardMatrix", () => {
  it("fills a square grid with finder patterns in three corners", () => {
    const { modules, width } = placeholderCardMatrix();
    const at = (row: number, column: number) => modules[row * width + column];

    expect(width).toBe(CONTACT_CARD_MATRIX_SIZE);
    expect(modules).toHaveLength(width * width);
    for (const [top, left] of [[0, 0], [0, width - 7], [width - 7, 0]]) {
      expect(at(top, left)).toBe(true);
      expect(at(top + 1, left + 1)).toBe(false);
      expect(at(top + 3, left + 3)).toBe(true);
      expect(at(top + 6, left + 6)).toBe(true);
    }
    expect(at(7, 7)).toBe(false);
  });

  it("is stable and mixes dark and light modules in the data area", () => {
    const first = placeholderCardMatrix().modules;
    expect(first).toEqual(placeholderCardMatrix().modules);
    expect(first.some(Boolean)).toBe(true);
    expect(first.some((module) => !module)).toBe(true);
  });
});
