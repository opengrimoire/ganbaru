import { describe, expect, it } from "vitest";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import { contactsMutationErrorKey, describeCardError } from "./presentation";

const t: Translate = ((key, ...args) => translateFromPartialCatalog({}, key, ...args)) as Translate;

describe("contactsMutationErrorKey", () => {
  it("maps missing identity and revision failures to their own sentences", () => {
    expect(contactsMutationErrorKey("revision_conflict")).toBe("revisionConflict");
    expect(contactsMutationErrorKey("identity_unavailable")).toBe("identityPending");
    expect(contactsMutationErrorKey("invalid_card")).toBe("failed");
  });
});

describe("describeCardError", () => {
  it("explains each reason a code is missing and falls back for the rest", () => {
    const reasons = (["profile_incomplete", "key_unavailable", "identity_unavailable", "failed"] as const).map((code) => describeCardError(t, code));
    expect(new Set(reasons).size).toBe(4);
    expect(describeCardError(t, "revision_conflict")).toBe(reasons[3]);
  });
});
