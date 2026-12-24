import { beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  assetUrl: vi.fn((_path: string) => Promise.resolve("data:image/png;base64,")),
  drawing: vi.fn((_slug: string) => Promise.resolve(null)),
}));

vi.mock("$lib/api/project-icons", () => ({ projectIconAssetUrl: mocks.assetUrl }));
vi.mock("$lib/projects/icons/lucide-node", () => ({ loadLucideIconNode: mocks.drawing }));

const { loadProjectIconsAhead } = await import("./load-ahead");

const UPLOADED = `project-icons/${"a".repeat(64)}.png`;
const EMOJI = { id: "emoji-1", assetPath: `project-icons/${"b".repeat(64)}.png` };

describe("loading icons ahead", () => {
  beforeEach(() => vi.clearAllMocks());

  it("reads nothing for the seeded soundscape icons, which are bundled", async () => {
    await loadProjectIconsAhead(["lucide:audio-lines", "lucide:cloud-hail", "lucide:cloud-rain", "lucide:cloud-rain-wind"], []);
    expect(mocks.drawing).not.toHaveBeenCalled();
    expect(mocks.assetUrl).not.toHaveBeenCalled();
  });

  it("reads each other drawing and image once", async () => {
    await loadProjectIconsAhead(["lucide:rocket", "lucide:rocket:3", `asset:${UPLOADED}`, `asset:${UPLOADED}`, "custom-emoji:emoji-1", "custom-emoji:gone"], [EMOJI]);
    expect(mocks.drawing.mock.calls).toEqual([["rocket"]]);
    expect(mocks.assetUrl.mock.calls).toEqual([[UPLOADED], [EMOJI.assetPath]]);
  });

  it("still loads the others when one fails", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    mocks.drawing.mockRejectedValueOnce(new Error("offline"));
    await loadProjectIconsAhead(["lucide:rocket", `asset:${UPLOADED}`], []);
    expect(mocks.assetUrl).toHaveBeenCalledWith(UPLOADED);
    expect(warn).toHaveBeenCalledOnce();
    warn.mockRestore();
  });
});
