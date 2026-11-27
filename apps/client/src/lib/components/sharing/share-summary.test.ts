import { describe, expect, it } from "vitest";
import { formatAssetBytes, summaryIsEmpty, summaryItems } from "./share-summary";

describe("share summary", () => {
  it("lists only the kinds that hold something, in display order", () => {
    expect(summaryItems({ pages: 0, databases: 0, outsideLinks: 0, tasks: 4, channels: 1, files: 0, assetBytes: 0, capped: false, earlierShares: [] })).toEqual([
      { kind: "tasks", count: 4 },
      { kind: "channels", count: 1 },
    ]);
  });

  it("lists databases after pages and leaves links out of the shared items", () => {
    expect(summaryItems({ pages: 2, databases: 1, outsideLinks: 3, tasks: 0, channels: 0, files: 0, assetBytes: 0, capped: false, earlierShares: [] })).toEqual([
      { kind: "pages", count: 2 },
      { kind: "databases", count: 1 },
    ]);
  });

  it("is empty when nothing is inside, whatever the byte count says", () => {
    expect(summaryIsEmpty({ pages: 0, databases: 0, outsideLinks: 0, tasks: 0, channels: 0, files: 0, assetBytes: 0, capped: false, earlierShares: [] })).toBe(true);
    expect(summaryIsEmpty({ pages: 1, databases: 0, outsideLinks: 0, tasks: 0, channels: 0, files: 0, assetBytes: 0, capped: false, earlierShares: [] })).toBe(false);
  });

  it("formats sizes with the unit that fits and nothing for no bytes", () => {
    expect(formatAssetBytes("en", 0)).toBeNull();
    expect(formatAssetBytes("en", Number.NaN)).toBeNull();
    expect(formatAssetBytes("en", 512)).toBe("512 byte");
    expect(formatAssetBytes("en", 1_500_000)).toBe("1.5 MB");
    expect(formatAssetBytes("en", 25_000_000_000)).toBe("25 GB");
  });
});
