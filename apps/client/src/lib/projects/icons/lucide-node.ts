import { projectAppIconNode } from "./app-icons";
import type { ProjectLucideIconNode } from "./lucide-catalog.generated";

/** The drawing of a Lucide icon, or null when no icon has the slug. */
export type LucideIconDrawing = readonly ProjectLucideIconNode[] | null;

const loaded = new Map<string, LucideIconDrawing>();

/** The drawing of `slug` when it needs no loading, or undefined while the icon catalog has to be read for it. */
export function readyLucideIconNode(slug: string): LucideIconDrawing | undefined {
  return projectAppIconNode(slug) ?? loaded.get(slug);
}

/** Reads the drawing of `slug`, loading the icon catalog the first time. */
export async function loadLucideIconNode(slug: string): Promise<LucideIconDrawing> {
  const ready = readyLucideIconNode(slug);
  if (ready !== undefined) return ready;
  const { PROJECT_LUCIDE_ICONS } = await import("./lucide-catalog.generated");
  const drawing = PROJECT_LUCIDE_ICONS.find((icon) => icon.slug === slug)?.iconNode ?? null;
  loaded.set(slug, drawing);
  return drawing;
}
