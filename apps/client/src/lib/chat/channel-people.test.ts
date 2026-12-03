import { describe, expect, it } from "vitest";
import { chat as enChat } from "$lib/i18n/messages/en/chat";
import { chat as esChat } from "$lib/i18n/messages/es/chat";
import { peopleInTierOrder, projectMemberTier, splitMemberSection, type PersonTier, type TieredPerson } from "./channel-people";

function person(name: string, tier: PersonTier, isSelf = false): TieredPerson {
  return { name, tier, isSelf, personKey: `key:${name}` };
}

const english = (left: string, right: string) => left.localeCompare(right, "en", { sensitivity: "base" });

describe("peopleInTierOrder", () => {
  it("lists the owner, then administrators, then members, by name within a tier", () => {
    const ordered = peopleInTierOrder([
      person("Zoe", "member"),
      person("bob", "administrator"),
      person("Ana", "member"),
      person("Olga", "owner"),
      person("Al", "administrator"),
    ], english);
    expect(ordered.map((entry) => entry.name)).toEqual(["Olga", "Al", "bob", "Ana", "Zoe"]);
  });

  it("puts the reader first in their own tier only", () => {
    const ordered = peopleInTierOrder([
      person("Ana", "member"),
      person("Zed", "member", true),
      person("Olga", "owner"),
    ], english);
    expect(ordered.map((entry) => entry.name)).toEqual(["Olga", "Zed", "Ana"]);
  });

  it("compares names in the reader's locale", () => {
    const people = [person("Zoe", "member"), person("Ängel", "member"), person("Bruno", "member")];
    expect(peopleInTierOrder(people, (left, right) => left.localeCompare(right, "sv")).map((entry) => entry.name))
      .toEqual(["Bruno", "Zoe", "Ängel"]);
    expect(peopleInTierOrder(people, (left, right) => left.localeCompare(right, "de")).map((entry) => entry.name))
      .toEqual(["Ängel", "Bruno", "Zoe"]);
  });

  it("orders people with the same name by person key, so the order is stable", () => {
    const ordered = peopleInTierOrder([
      { name: "Sam", tier: "member", isSelf: false, personKey: "b" },
      { name: "Sam", tier: "member", isSelf: false, personKey: "a" },
    ], english);
    expect(ordered.map((entry) => entry.personKey)).toEqual(["a", "b"]);
  });
});

describe("projectMemberTier", () => {
  it("reads the owner from the grant source or level, administrators from full access, and members otherwise", () => {
    expect(projectMemberTier({ source: "owner", level: null })).toBe("owner");
    expect(projectMemberTier({ source: "direct", level: "owner" })).toBe("owner");
    expect(projectMemberTier({ source: "direct", level: "full_access" })).toBe("administrator");
    expect(projectMemberTier({ source: "direct", level: "can_edit" })).toBe("member");
    expect(projectMemberTier({ source: "direct", level: "can_view" })).toBe("member");
    expect(projectMemberTier({ source: "direct", level: null })).toBe("member");
  });
});

describe("splitMemberSection", () => {
  const rows = (count: number) => Array.from({ length: count }, (_, index) => `row ${index + 1}`);

  it("shows four and five rows in full", () => {
    expect(splitMemberSection(rows(4))).toEqual({ kind: "all", rows: rows(4) });
    expect(splitMemberSection(rows(5))).toEqual({ kind: "all", rows: rows(5) });
  });

  it("summarizes from six rows: four shown, the fifth named, and every row not shown counted", () => {
    expect(splitMemberSection(rows(6))).toEqual({ kind: "summarized", shown: rows(4), next: "row 5", hiddenCount: 2 });
    expect(splitMemberSection(rows(7))).toEqual({ kind: "summarized", shown: rows(4), next: "row 5", hiddenCount: 3 });
  });

  it("keeps four rows shown for a long list", () => {
    const split = splitMemberSection(rows(40));
    expect(split.kind === "summarized" ? [split.shown.length, split.next, split.hiddenCount] : null).toEqual([4, "row 5", 36]);
  });

  it("shows nothing for an empty list", () => {
    expect(splitMemberSection([])).toEqual({ kind: "all", rows: [] });
  });
});

describe("member section summary wording", () => {
  it("names one other member or agent, then counts more of them, in English", () => {
    const organization = enChat.organization;
    expect(`${organization.summaryLead("Ana")} ${organization.otherMembers(1)}`).toBe("Ana and another member");
    expect(`${organization.summaryLead("Ana")} ${organization.otherMembers(2)}`).toBe("Ana and 2 other members");
    expect(organization.otherAgents(1)).toBe("another agent");
    expect(organization.otherAgents(5)).toBe("5 other agents");
  });

  it("names one other member or agent, then counts more of them, in Spanish", () => {
    const organization = esChat.organization;
    expect(`${organization.summaryLead("Ana")} ${organization.otherMembers(1)}`).toBe("Ana y otro miembro");
    expect(`${organization.summaryLead("Ana")} ${organization.otherMembers(3)}`).toBe("Ana y 3 miembros más");
    expect(organization.otherAgents(1)).toBe("otro agente");
    expect(organization.otherAgents(2)).toBe("2 agentes más");
  });
});
