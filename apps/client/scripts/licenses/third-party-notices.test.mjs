import { describe, expect, it } from "vitest";
import { listPackages } from "./third-party-notices.mjs";

describe("listPackages", () => {
  it("joins the licenses and authors of two versions in the same way for any order of packages", () => {
    const packages = [
      { name: "b", authors: ["Two", "One, Inc."], license: "MIT/Apache-2.0", directory: "" },
      { name: "b", authors: ["One, Inc."], license: "MIT", directory: "" },
      { name: "a", authors: [], license: "ISC", directory: "" },
    ];
    const list = ["a (ISC)", "b (MIT, MIT OR Apache-2.0) by One, Inc.; Two"];
    expect(listPackages(packages)).toEqual(list);
    expect(listPackages(packages.toReversed())).toEqual(list);
  });
});
