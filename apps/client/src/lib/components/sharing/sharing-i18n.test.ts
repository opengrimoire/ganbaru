import { describe, expect, it } from "vitest";
import { ACCESS_LEVELS, COLLABORATION_ERROR_CODES, EARLIER_SHARE_EFFECTS, LAPSED_CHANGES, SHARED_SCOPE_KINDS } from "$lib/api/collaboration";
import { GRANTABLE_ACCESS_LEVELS } from "$lib/components/contacts/model";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";

const catalogs = [
  ["English", en.collaboration],
  ["Spanish", es.collaboration],
] as const;

/** Short labels and errors in the dialog read as phrases: one clause, no closing period. */
function expectPhrase(text: string): void {
  expect(text.length).toBeGreaterThan(0);
  expect(text.endsWith(".")).toBe(false);
  expect(text).not.toContain(". ");
}

/** Descriptions are one sentence. */
function expectOneSentence(text: string): void {
  expect(text.endsWith(".")).toBe(true);
  expect(text.slice(0, -1)).not.toContain(". ");
}

describe("share dialog text", () => {
  it.each(catalogs)("names every access level and describes the grantable ones in %s", (_language, collaboration) => {
    for (const level of ACCESS_LEVELS) expectPhrase(collaboration.share.level[level]);
    for (const level of GRANTABLE_ACCESS_LEVELS) expectPhrase(collaboration.share.level.summary[level]);
  });

  it.each(catalogs)("words every collaboration error code as one phrase in %s", (_language, collaboration) => {
    for (const code of COLLABORATION_ERROR_CODES) expectPhrase(collaboration.share.error[code]);
  });

  it.each(catalogs)("names every kind of shared item for the confirmations in %s", (_language, collaboration) => {
    for (const kind of SHARED_SCOPE_KINDS) {
      expectPhrase(collaboration.share.thisItem[kind]);
      expect(collaboration.share.confirm.remove("Ana", collaboration.share.thisItem[kind])).toContain("Ana");
    }
  });

  it.each(catalogs)("keeps the general access and stop texts to one phrase in %s", (_language, collaboration) => {
    const { generalAccess, stop, confirm } = collaboration.share;
    for (const text of [generalAccess.fixed, generalAccess.closed, generalAccess.blocked, stop.description]) expectPhrase(text);
    expect(generalAccess.inheritNamed("Garden")).toContain("Garden");
    expect(generalAccess.closedNamed("Garden")).toContain("Garden");
    expect(generalAccess.blockedNamed("Garden")).toContain("Garden");
    for (const text of [confirm.removeMessage, confirm.leaveMessage, confirm.withdrawMessage, confirm.stopMessage, confirm.stopMessageProject]) expectOneSentence(text);
    expect(confirm.transferMessage("Ana")).toContain("Ana");
  });

  it.each(catalogs)("words every effect of a project share on an earlier share as one phrase in %s", (_language, collaboration) => {
    const { summary } = collaboration.share;
    for (const effect of EARLIER_SHARE_EFFECTS) expectPhrase(summary.earlier[effect]);
    for (const text of [summary.earlier.joinsAlone, summary.earlier.joinedAlone]) expectPhrase(text);
    for (const text of [summary.notShared, summary.cleared, summary.earlierHeading]) expectPhrase(text);
  });

  it.each(catalogs)("puts the names and counts into the summary and status lines in %s", (_language, collaboration) => {
    const { summary, status, toast } = collaboration.share;
    expect(summary.line("3 pages")).toContain("3 pages");
    expect(summary.pages(1, "1")).not.toBe(summary.pages(2, "1"));
    expect(summary.filesSize("1 MB")).toContain("1 MB");
    expect(status.inheritedFrom("Garden")).toContain("Garden");
    expect(status.invitedExpires("Dec 5")).toContain("Dec 5");
    expect(status.endsOn("Dec 5")).toContain("Dec 5");
    expect(toast.left("Garden")).toContain("Garden");
    expect(toast.ownershipOffered("Ana")).toContain("Ana");
    expect(toast.codeCopied("Dec 5")).toContain("Dec 5");
    expect(toast.agentsRemoved(3)).toContain("3");
    expect(toast.agentsRemoved(1)).not.toBe(toast.agentsRemoved(2));
  });

  it.each(catalogs)("says each connectivity state and lapsed change in one sentence in %s", (_language, collaboration) => {
    const { noServer, paused, resume, unreachable, busy, partial, stopped, refused, lapsed, lapsedResend, sendAgain, setUp, review } = collaboration.connectivity;
    expectPhrase(noServer);
    const problems = [unreachable, busy, partial, stopped, refused].flatMap((texts) => Object.values(texts));
    for (const text of [...problems, paused, resume, setUp, review, sendAgain]) expectPhrase(text);
    for (const change of LAPSED_CHANGES) {
      expectPhrase(lapsed[change]("Ana"));
      expect(lapsed[change]("Ana")).toContain("Ana");
      expectPhrase(lapsedResend[change]("Ana"));
      expect(lapsedResend[change]("Ana")).toContain("Ana");
    }
  });
});

/** Every text a catalog section shows, with its formatters called on sample values. */
function texts(section: unknown): string[] {
  if (typeof section === "string") return [section];
  if (typeof section === "function") return [(section as (...args: string[]) => string)("Ana", "Ana")];
  if (section !== null && typeof section === "object") return Object.values(section).flatMap(texts);
  return [];
}

describe("share dialog vocabulary", () => {
  const JARGON = /\b(space|anchor|mailbox|redeem|scope|capabilit)/i;

  it("uses no internal words in the English share text", () => {
    for (const text of texts(en.collaboration.share)) expect(text).not.toMatch(JARGON);
  });

  it("says computadora, never equipo, in Spanish", () => {
    for (const text of texts(es.collaboration)) expect(text).not.toMatch(/\bequipo\b/i);
  });
});

describe("shared indicator text", () => {
  it.each(catalogs)("words every Shared with me note and the access failure as one phrase in %s", (_language, collaboration) => {
    const { note, shareFailed } = collaboration.indicators;
    for (const text of [note.joining, note.ended, note.notOpenable, shareFailed]) expectPhrase(text);
  });

  it.each(catalogs)("labels a shared badge for every kind in %s", (_language, collaboration) => {
    for (const kind of SHARED_SCOPE_KINDS) {
      expectPhrase(collaboration.indicators.sharedWithYou(kind));
      expect(collaboration.indicators.sharedByYou(kind, 2, "2")).toContain("2");
    }
  });

  it("agrees the Spanish shared word with the kind's gender", () => {
    const { sharedWithYou } = es.collaboration.indicators;
    expect(sharedWithYou("notes_page")).toMatch(/^Compartida/);
    expect(sharedWithYou("chat_conversation")).toMatch(/^Compartida/);
    expect(sharedWithYou("notes_folder")).toMatch(/^Compartida/);
    expect(sharedWithYou("project")).toMatch(/^Compartido/);
    expect(sharedWithYou("chat_channel")).toMatch(/^Compartido/);
  });
});

describe("agent grants text", () => {
  it.each(catalogs)("describes every grant state in one sentence and labels each control as a phrase in %s", (_language, collaboration) => {
    const grants = collaboration.agentGrants;
    for (const text of [grants.description("Garden"), grants.descriptionUnnamed, grants.noAgents, grants.notOffered, grants.capReached, ...Object.values(grants.block)]) {
      expectOneSentence(text);
    }
    for (const text of [grants.heading, grants.loading, grants.loadFailed, grants.rereadFailed, grants.openSettings, grants.everyone, grants.allow, ...Object.values(grants.standing)]) {
      expectPhrase(text);
    }
    expect(grants.description("Garden")).toContain("Garden");
    for (const text of [grants.heading, grants.description("Garden"), grants.descriptionUnnamed, grants.capReached, ...Object.values(grants.standing)]) {
      expect(text).not.toMatch(/\b(space|espacio)\b/i);
    }
    expectPhrase(grants.allowLabel("Helper"));
    expect(grants.ceilingLabel("Ana", "Helper")).toContain("Ana");
    expect(grants.revoke("Ana", "Helper")).toContain("Helper");
  });
});
