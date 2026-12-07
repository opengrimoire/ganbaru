import { readDrawingPng, type Drawing } from "./drawing";
import type { QuickNoteImage } from "./types";

/** Hashes remembered as plain images; images are content addressed, so an entry never goes stale. */
const PLAIN_IMAGE_LIMIT = 256;

export interface QuickNoteDrawingProbe {
  /**
   * The drawing an image carries, or null for a plain image, an image whose drawing chunk cannot be used, or bytes
   * that could not be read.
   */
  read(image: QuickNoteImage): Promise<Drawing | null>;
}

/**
 * Finds the drawings Quick note images carry. Images found to be plain are remembered by hash, so opening them again
 * goes straight to the image viewer; read failures are not remembered, since the bytes may arrive later.
 */
export function createQuickNoteDrawingProbe(readBlob: (image: QuickNoteImage) => Promise<Blob>): QuickNoteDrawingProbe {
  const plain = new Set<string>();

  function rememberPlain(sha256: string): void {
    if (plain.size >= PLAIN_IMAGE_LIMIT) {
      const oldest = plain.values().next();
      if (!oldest.done) plain.delete(oldest.value);
    }
    plain.add(sha256);
  }

  return {
    async read(image) {
      if (image.contentType !== "image/png" || plain.has(image.sha256)) return null;
      let bytes: Uint8Array;
      try {
        bytes = new Uint8Array(await (await readBlob(image)).arrayBuffer());
      } catch (error: unknown) {
        console.warn("quick note image could not be checked for a drawing", error);
        return null;
      }
      const result = readDrawingPng(bytes);
      if (result.status === "found") return result.drawing;
      if (result.status === "invalid") console.warn("quick note drawing could not be read", result.reason);
      rememberPlain(image.sha256);
      return null;
    },
  };
}
