import { describe, expect, it } from "vitest";

import { NOTES_REFUSAL_CODES, notesFailureRetryable, notesRefusalCode } from "./refusals";

function refusal(code: string): Error {
  return new Error(`Notes refused (${code}): diagnostic text`);
}

describe("notesRefusalCode", () => {
  it("reads every code the guard sends", () => {
    for (const code of NOTES_REFUSAL_CODES) expect(notesRefusalCode(refusal(code))).toBe(code);
  });

  it("finds the code in a plain string rejection", () => {
    expect(notesRefusalCode("Notes refused (not_permitted): no edit access")).toBe("not_permitted");
  });

  it("returns null for other failures and unknown codes", () => {
    expect(notesRefusalCode(new Error("database is locked"))).toBeNull();
    expect(notesRefusalCode(refusal("made_up"))).toBeNull();
    expect(notesRefusalCode(undefined)).toBeNull();
  });
});

describe("notesFailureRetryable", () => {
  it("offers a retry for ordinary failures and refusals that may clear on their own", () => {
    expect(notesFailureRetryable(new Error("database is locked"))).toBe(true);
    expect(notesFailureRetryable(refusal("unresolved"))).toBe(true);
    expect(notesFailureRetryable(refusal("no_identity"))).toBe(true);
  });

  it("offers no retry for refusals a retry cannot change", () => {
    expect(notesFailureRetryable(refusal("not_permitted"))).toBe(false);
    expect(notesFailureRetryable(refusal("across_spaces"))).toBe(false);
    expect(notesFailureRetryable(refusal("shared_subpages"))).toBe(false);
    expect(notesFailureRetryable(refusal("not_nameable"))).toBe(false);
  });
});
