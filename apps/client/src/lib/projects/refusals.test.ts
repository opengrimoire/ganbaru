import { describe, expect, it } from "vitest";

import { en } from "$lib/i18n/messages/en";
import { LocalizedError, localizedErrorText } from "$lib/i18n/user-errors";
import { assigneeFailureReason } from "./assignees";
import { localizedProjectsRefusal, PROJECTS_REFUSAL_CODES, projectsRefusalCode, withLocalizedProjectsRefusal } from "./refusals";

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

describe("localizedProjectsRefusal", () => {
  it("explains the refusals a person can act on", () => {
    expect(localizedErrorText(localizedProjectsRefusal(refusal("not_permitted")))).toBe(en.projects.access.refusals.notPermitted);
    expect(localizedErrorText(localizedProjectsRefusal(refusal("personal_value")))).toBe(en.projects.access.refusals.personalValue);
    expect(localizedErrorText(localizedProjectsRefusal("Projects refused (external_folder): device folder")))
      .toBe(en.projects.access.refusals.externalFolder);
  });

  it("keeps the refusal as the cause, so its code still reads", () => {
    const original = refusal("not_permitted");
    const wrapped = localizedProjectsRefusal(original);
    expect(wrapped).toBeInstanceOf(LocalizedError);
    expect(wrapped instanceof LocalizedError ? wrapped.cause : null).toBe(original);
    expect(projectsRefusalCode(wrapped)).toBe("not_permitted");
  });

  it("leaves refusals with surface text, other failures, and localized failures unchanged", () => {
    const notAssignable = refusal("not_assignable");
    expect(localizedProjectsRefusal(notAssignable)).toBe(notAssignable);
    expect(assigneeFailureReason(localizedProjectsRefusal(notAssignable))).toBe("not_assignable");
    const unresolved = refusal("unresolved");
    expect(localizedProjectsRefusal(unresolved)).toBe(unresolved);
    const other = new Error("database is locked");
    expect(localizedProjectsRefusal(other)).toBe(other);
    const localized = new LocalizedError("Already explained", { cause: refusal("not_permitted") });
    expect(localizedProjectsRefusal(localized)).toBe(localized);
  });

  it("rejects a wrapped command with the localized refusal and passes answers through", async () => {
    await expect(withLocalizedProjectsRefusal(() => Promise.reject(refusal("not_permitted"))))
      .rejects.toThrow(en.projects.access.refusals.notPermitted);
    await expect(withLocalizedProjectsRefusal(() => Promise.resolve(7))).resolves.toBe(7);
  });
});
