import { describe, expect, it } from "vitest";
import { authorNames } from "./dependency-manifests.mjs";

describe("authorNames", () => {
  it("keeps only the names, also when one field holds several", () => {
    expect(authorNames(["Ann Lee <ann@example.com> (https://example.com)", "Bo; Cy", "Di di@example.com", "<e@example.com>"]))
      .toEqual(["Ann Lee", "Bo", "Cy", "Di"]);
  });
});
