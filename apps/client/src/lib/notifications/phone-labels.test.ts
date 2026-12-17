import { describe, expect, it } from "vitest";
import { es } from "$lib/i18n/messages/es";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import { buildPhoneLabels, type PhoneLabels } from "./phone-labels";

const english = ((key, ...args) => translateFromPartialCatalog({}, key, ...args)) as Translate;
const spanish = ((key, ...args) => translateFromPartialCatalog(es, key, ...args)) as Translate;

/** The placeholders each template must keep, matching what the Rust side fills in. */
const PLACEHOLDERS: Record<Exclude<keyof PhoneLabels, "version">, readonly string[]> = {
  directTitle: ["{author}"],
  mentionTitle: ["{author}", "{channel}"],
  directFrom: ["{author}", "{count}"],
  mentionFrom: ["{author}", "{count}", "{channel}"],
  directMany: ["{count}"],
  mentionMany: ["{count}", "{channel}"],
  messageBody: [],
  unknownAuthor: [],
  noteMention: ["{author}"],
  noteMentionUnknown: [],
  untitledPage: [],
  notePrivateBody: ["{page}"],
  channelName: [],
  channelDescription: [],
};

describe("buildPhoneLabels", () => {
  it("fills English templates with placeholders where the values go", () => {
    const labels = buildPhoneLabels(english);
    expect(labels.version).toBe(1);
    expect(labels.mentionFrom).toBe("{author} mentioned you {count} times in #{channel}");
    expect(labels.notePrivateBody).toBe("Open {page}");
    expect(labels.channelName).toBe("Messages and mentions");
  });

  it.each([
    ["English", english],
    ["Spanish", spanish],
  ])("keeps every placeholder and stays within the stored length in %s", (_language, t) => {
    const labels = buildPhoneLabels(t);
    for (const [field, placeholders] of Object.entries(PLACEHOLDERS)) {
      const value = labels[field as keyof typeof PLACEHOLDERS];
      expect(value.trim(), field).not.toBe("");
      expect(value.length, field).toBeLessThanOrEqual(200);
      expect(value, field).not.toMatch(/^[a-zA-Z]+(\.[a-zA-Z]+)+$/);
      for (const placeholder of placeholders) expect(value, field).toContain(placeholder);
    }
  });
});
