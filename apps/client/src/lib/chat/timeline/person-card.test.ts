import { describe, expect, it } from "vitest";
import type { ChatConversationPersonRead } from "$lib/chat/contracts";
import { keyHue } from "$lib/components/sharing/person-color";
import {
  authorPersonCardSubject,
  canOfferDirectMessage,
  personBlockOffer,
  differingPublishedName,
  mentionPersonCardSubject,
  personCardAvatar,
  type ChatPersonCardSubject,
} from "./person-card";

const ana: ChatConversationPersonRead = {
  participantId: "person:ana",
  displayName: "Ana",
  publishedName: "Ana Ruiz",
  fullName: "Ana Ruiz Soto",
  personKey: "key-ana",
  hue: 210,
  isSelf: false,
};
const me: ChatConversationPersonRead = {
  participantId: "person:me",
  displayName: null,
  publishedName: null,
  fullName: null,
  personKey: null,
  hue: null,
  isSelf: true,
};

describe("author card subjects", () => {
  it("describes another person with their standing and published name", () => {
    expect(authorPersonCardSubject({
      kind: "person", name: "Bee", publishedName: "Beatriz", fullName: "Beatriz Ruiz", personKey: "key-bea", hue: 40, left: true,
    })).toEqual({
      kind: "person", name: "Bee", publishedName: "Beatriz", fullName: "Beatriz Ruiz", personKey: "key-bea", hue: 40, standing: "left",
    });
  });

  it("describes a published agent with its owner", () => {
    expect(authorPersonCardSubject({
      kind: "published_agent", name: "Atlas", ownerName: "Bob", hue: 12, left: false, ownAgent: false,
    })).toEqual({ kind: "published_agent", name: "Atlas", ownerName: "Bob", hue: 12, left: false });
  });

  it("leaves the local person, local participants, and unverified authors to other cards", () => {
    expect(authorPersonCardSubject({ kind: "self", name: "Me" })).toBeNull();
    expect(authorPersonCardSubject({ kind: "participant", name: "Codex" })).toBeNull();
    expect(authorPersonCardSubject({ kind: "unknown", name: "Unknown" })).toBeNull();
    expect(authorPersonCardSubject({ kind: "snapshot", name: "Old name" })).toBeNull();
  });
});

describe("mention card subjects", () => {
  it("shows the posted name with an unknown standing before the people are read", () => {
    expect(mentionPersonCardSubject("person:ana", "@Ana R", null)).toEqual({
      kind: "person", name: "Ana R", publishedName: null, fullName: null, personKey: null, hue: keyHue("person:ana"), standing: "unknown",
    });
  });

  it("names a current reader as this device knows them", () => {
    expect(mentionPersonCardSubject("person:ana", "@Annie", [me, ana])).toEqual({
      kind: "person", name: "Ana", publishedName: "Ana Ruiz", fullName: "Ana Ruiz Soto", personKey: "key-ana", hue: 210, standing: "member",
    });
  });

  it("marks a person who no longer reads the conversation as absent", () => {
    expect(mentionPersonCardSubject("person:gone", "@Gone", [me, ana])).toMatchObject({ name: "Gone", standing: "absent", personKey: null });
  });

  it("keeps the posted name and a key hue when the reader is unnamed", () => {
    const unnamed = { ...ana, displayName: null, hue: null };
    expect(mentionPersonCardSubject("person:ana", "@Annie", [unnamed])).toMatchObject({ name: "Annie", hue: keyHue("key-ana") });
  });
});

describe("published names", () => {
  it("shows a published name only when it reads differently", () => {
    expect(differingPublishedName("Bee", "Beatriz")).toBe("Beatriz");
    expect(differingPublishedName("Ana", " ana ")).toBeNull();
    expect(differingPublishedName("Ana", null)).toBeNull();
    expect(differingPublishedName("Ana", "  ")).toBeNull();
  });
});

describe("card avatars and actions", () => {
  const member: ChatPersonCardSubject = {
    kind: "person", name: "Ana", publishedName: null, fullName: null, personKey: "key-ana", hue: 210, standing: "member",
  };

  it("draws a known person by key and an unknown one by name", () => {
    expect(personCardAvatar(member)).toMatchObject({ kind: "person", personKey: "key-ana", left: false });
    expect(personCardAvatar({ ...member, personKey: null })).toEqual({ kind: "unknown", name: "Ana" });
    expect(personCardAvatar({ kind: "published_agent", name: "Atlas", ownerName: null, hue: 3, left: true }))
      .toMatchObject({ kind: "published_agent", left: true, ownAgent: false });
  });

  it("offers a direct message only to a current member with a key, outside a direct conversation", () => {
    const none = new Set<string>();
    expect(canOfferDirectMessage(member, false, none)).toBe(true);
    expect(canOfferDirectMessage(member, true, none)).toBe(false);
    expect(canOfferDirectMessage({ ...member, standing: "left" }, false, none)).toBe(false);
    expect(canOfferDirectMessage({ ...member, standing: "unknown" }, false, none)).toBe(false);
    expect(canOfferDirectMessage({ ...member, personKey: null }, false, none)).toBe(false);
    expect(canOfferDirectMessage({ kind: "published_agent", name: "Atlas", ownerName: "Bob", hue: 3, left: false }, false, none)).toBe(false);
  });

  it("offers no direct message to a blocked person", () => {
    expect(canOfferDirectMessage(member, false, new Set(["key-ana"]))).toBe(false);
    expect(canOfferDirectMessage(member, false, new Set(["key-bob"]))).toBe(true);
  });

  it("offers to block a known person and to unblock a blocked one, never a published agent", () => {
    expect(personBlockOffer(member, new Set())).toBe("block");
    expect(personBlockOffer({ ...member, standing: "left" }, new Set())).toBe("block");
    expect(personBlockOffer(member, new Set(["key-ana"]))).toBe("unblock");
    expect(personBlockOffer({ ...member, personKey: null }, new Set())).toBeNull();
    expect(personBlockOffer({ kind: "published_agent", name: "Atlas", ownerName: "Bob", hue: 3, left: false }, new Set()))
      .toBeNull();
  });
});
