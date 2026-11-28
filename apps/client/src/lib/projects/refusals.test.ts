import { describe, expect, it } from "vitest";

import { PROJECTS_REFUSAL_CODES, projectsRefusalCode } from "./refusals";

function refusal(code: string): Error {
  return new Error(`Projects refused (${code}): diagnostic text`);
}

describe("projectsRefusalCode", () => {
  it("reads every code the guard sends", () => {
    for (const code of PROJECTS_REFUSAL_CODES) expect(projectsRefusalCode(refusal(code))).toBe(code);
  });

  it("finds the code in a plain string rejection", () => {
    expect(projectsRefusalCode("Projects refused (not_assignable): no access")).toBe("not_assignable");
  });

  it("returns null for other failures, unknown codes, and another guard's refusal", () => {
    expect(projectsRefusalCode(new Error("database is locked"))).toBeNull();
    expect(projectsRefusalCode(refusal("made_up"))).toBeNull();
    expect(projectsRefusalCode("Notes refused (not_permitted): no edit access")).toBeNull();
    expect(projectsRefusalCode(undefined)).toBeNull();
  });
});
