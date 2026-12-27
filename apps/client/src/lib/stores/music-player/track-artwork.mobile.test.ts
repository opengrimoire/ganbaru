import { beforeEach, describe, expect, it, vi } from "vitest";
import { loadTrackArtwork } from "./track-artwork.mobile";

const api = vi.hoisted(() => ({
  loadArtworkDataUrl: vi.fn(),
  loadEmbeddedArtworkDataUrl: vi.fn(),
  loadMusicArtworkAssetDataUrl: vi.fn(),
}));
vi.mock("$lib/api/music", () => api);

describe("Android track artwork", () => {
  beforeEach(() => { vi.resetAllMocks(); });

  it("reads a managed cover from the vault", async () => {
    const reference = `music/artwork/${"a".repeat(64)}.png`;
    api.loadMusicArtworkAssetDataUrl.mockResolvedValue("data:managed");
    await expect(loadTrackArtwork({ kind: "local-file", path: "content://track", artworkPath: reference }, 1)).resolves.toBe("data:managed");
    expect(api.loadMusicArtworkAssetDataUrl).toHaveBeenCalledWith(reference);
  });

  it("falls back to the cover inside the media file", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    api.loadArtworkDataUrl.mockRejectedValue(new Error("gone"));
    api.loadEmbeddedArtworkDataUrl.mockResolvedValue("data:embedded");
    await expect(loadTrackArtwork({ kind: "local-file", path: "content://track", artworkPath: "content://cover" }, 1)).resolves.toBe("data:embedded");
    expect(api.loadEmbeddedArtworkDataUrl).toHaveBeenCalledWith("content://track");
  });

  it("reports a track without any cover", async () => {
    api.loadEmbeddedArtworkDataUrl.mockResolvedValue(null);
    await expect(loadTrackArtwork({ kind: "local-file", path: "content://track", artworkPath: null }, 1)).resolves.toBeNull();
  });
});
