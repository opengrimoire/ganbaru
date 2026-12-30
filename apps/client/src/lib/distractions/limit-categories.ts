import type { EventColor } from "$lib/calendar/types";
import { distractionsCategoryLabelKey } from "./category-label";
import {
  DISTRACTIONS_CATEGORY_IDS,
  type DistractionsCategoryId,
  type DistractionsCustomCategory,
  type DistractionsUsageLimit,
} from "./rules";
import { distractionsSourceColor } from "./source-colors";

/** A category that a usage limit can count, ready to show. */
export interface DistractionsLimitCategoryOption {
  id: string;
  name: string;
  color: EventColor;
}

/**
 * Lists every category that a limit can count, the built-in ones first.
 *
 * Each category keeps one color, so it looks the same in every limit.
 *
 * @param customCategories - The categories that the user made.
 * @param label - Names a built-in category in the current language.
 * @returns The categories in the order that a chooser shows them.
 */
export function distractionsLimitCategoryOptions(
  customCategories: readonly DistractionsCustomCategory[],
  label: (key: ReturnType<typeof distractionsCategoryLabelKey>, id: DistractionsCategoryId) => string,
): DistractionsLimitCategoryOption[] {
  return [
    ...DISTRACTIONS_CATEGORY_IDS.map((id) => ({ id, name: label(distractionsCategoryLabelKey(id), id) })),
    ...customCategories.map(({ id, name }) => ({ id, name })),
  ].map((category, index) => ({ ...category, color: distractionsSourceColor(index) }));
}

/**
 * Picks the categories of one limit out of the available ones.
 *
 * @param options - Every category that exists.
 * @param ids - The category identifiers that the limit counts.
 * @returns The counted categories in chooser order; an identifier without a category is left out.
 */
export function distractionsLimitCategories(
  options: readonly DistractionsLimitCategoryOption[],
  ids: readonly string[],
): DistractionsLimitCategoryOption[] {
  return options.filter((option) => ids.includes(option.id));
}

/**
 * Names a usage limit. The limit of a category shows the name of its category, which follows the language and a
 * rename of the category; any other limit shows its stored name.
 *
 * @param limit - The limit to name.
 * @param options - Every category that exists.
 * @returns The name to show.
 */
export function distractionsLimitName(
  limit: Pick<DistractionsUsageLimit, "name" | "ownerCategory">,
  options: readonly DistractionsLimitCategoryOption[],
): string {
  if (!limit.ownerCategory) return limit.name;
  return options.find((option) => option.id === limit.ownerCategory)?.name ?? limit.name;
}
