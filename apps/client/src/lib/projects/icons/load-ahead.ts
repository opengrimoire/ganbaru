import { projectIconAssetUrl } from "$lib/api/project-icons";
import { BUNDLED_PROJECT_ICONS } from "$lib/projects/icons/bundled-icons";
import { loadLucideIconNode } from "$lib/projects/icons/lucide-node";
import { parseProjectIcon } from "$lib/projects/icons/values";
import type { ProjectCustomEmoji } from "$lib/projects/types";

/**
 * Loads what the icons need before a `ProjectIcon` shows them: the drawings that are not bundled, and the images of
 * uploaded icons and custom emojis. An icon that fails is left to its own `ProjectIcon`, which tries again.
 */
export async function loadProjectIconsAhead(
  names: readonly string[],
  customEmojis: readonly Pick<ProjectCustomEmoji, "id" | "assetPath">[],
): Promise<void> {
  const slugs = new Set<string>();
  const paths = new Set<string>();
  for (const name of names) {
    const icon = parseProjectIcon(name);
    if (icon.kind === "lucide" && !BUNDLED_PROJECT_ICONS[icon.slug]) slugs.add(icon.slug);
    if (icon.kind === "asset") paths.add(icon.relativePath);
    if (icon.kind === "custom-emoji") {
      const emoji = customEmojis.find((entry) => entry.id === icon.id);
      if (emoji) paths.add(emoji.assetPath);
    }
  }
  const results = await Promise.allSettled([
    ...[...slugs].map((slug) => loadLucideIconNode(slug)),
    ...[...paths].map((path) => projectIconAssetUrl(path)),
  ]);
  const failures = results.flatMap((result) => (result.status === "rejected" ? [result.reason as unknown] : []));
  if (failures.length > 0) console.warn("Some icons could not load ahead of their place", failures);
}
