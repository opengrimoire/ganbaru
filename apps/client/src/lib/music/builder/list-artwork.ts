import type { LocalRootBinding, MusicItemListEntry } from "$lib/music/library/contracts";
import { sidecarArtworkRelativePath } from "$lib/music/artwork-identity";
import { resolveLocalMusicPath } from "$lib/music/platform-paths";
import { isManagedMusicArtworkReference } from "$lib/music/managed-artwork";
import { BUILD_PLATFORM_PROFILE } from "$lib/platform";

export type MusicListArtworkSource =
  | { kind: "asset"; reference: string }
  | { kind: "file"; path: string }
  | { kind: "embedded"; path: string; identity: string };

/** Resolves list artwork from the same scanner metadata used by Review. */
export function musicListArtworkSource(
  item: MusicItemListEntry,
  bindings: readonly LocalRootBinding[],
): MusicListArtworkSource | null {
  if (isManagedMusicArtworkReference(item.artworkOverride)) {
    return { kind: "asset", reference: item.artworkOverride };
  }
  if (item.sourceKind !== "local-file" || !item.localRootId) return null;
  const root = bindings.find((binding) => binding.rootId === item.localRootId)?.folderPath;
  if (!root) return null;
  if (item.originalArtworkIdentity?.startsWith("sidecar:")) {
    const sidecar = sidecarArtworkRelativePath(item.originalArtworkIdentity);
    return sidecar ? { kind: "file", path: resolveLocalMusicPath(root, sidecar) } : null;
  }
  if (item.originalArtworkIdentity?.startsWith("embedded:") && item.relativePath) {
    return {
      kind: "embedded",
      path: resolveLocalMusicPath(root, item.relativePath),
      identity: item.originalArtworkIdentity,
    };
  }
  return null;
}

/** The file whose frame stands for a local video without artwork, or null for anything else and where no local video plays. */
export function musicListVideoPath(
  item: MusicItemListEntry,
  bindings: readonly LocalRootBinding[],
): string | null {
  if (BUILD_PLATFORM_PROFILE.shell !== "desktop" || item.sourceKind !== "local-file" || item.mediaKind !== "video") return null;
  if (item.availability !== "available" || !item.localRootId || !item.relativePath) return null;
  const root = bindings.find((binding) => binding.rootId === item.localRootId)?.folderPath;
  return root ? resolveLocalMusicPath(root, item.relativePath) : null;
}
