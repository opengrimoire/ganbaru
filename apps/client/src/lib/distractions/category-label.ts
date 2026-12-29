import type { TranslationKey } from "$lib/i18n/translator.svelte";
import type { DistractionsAppPlatform, DistractionsCategoryId } from "./rules";

/** The catalog keys that tell where a listed app runs. */
export const DISTRACTIONS_APP_PLATFORM_LABEL_KEYS = {
  mobile: "settings.distractions.apps.phone",
  desktop: "settings.distractions.apps.computer",
} as const satisfies Record<DistractionsAppPlatform, TranslationKey>;

type DistractionsCategoryLabelKey = Extract<TranslationKey, `settings.distractions.browser.categoryLabel.${string}`>;

const CATEGORY_LABEL_KEYS = {
  "social-media": "settings.distractions.browser.categoryLabel.socialMedia",
  streaming: "settings.distractions.browser.categoryLabel.streaming",
  news: "settings.distractions.browser.categoryLabel.news",
  sports: "settings.distractions.browser.categoryLabel.sports",
  nsfw: "settings.distractions.browser.categoryLabel.nsfw",
  gambling: "settings.distractions.browser.categoryLabel.gambling",
  gaming: "settings.distractions.browser.categoryLabel.gaming",
  shopping: "settings.distractions.browser.categoryLabel.shopping",
  dating: "settings.distractions.browser.categoryLabel.dating",
  trading: "settings.distractions.browser.categoryLabel.trading",
} as const satisfies Record<DistractionsCategoryId, DistractionsCategoryLabelKey>;

/**
 * The catalog key that names a built-in category.
 *
 * @param categoryId - The built-in category.
 * @returns A catalog key under `settings.distractions.browser.categoryLabel`.
 */
export function distractionsCategoryLabelKey(categoryId: DistractionsCategoryId): DistractionsCategoryLabelKey {
  return CATEGORY_LABEL_KEYS[categoryId];
}
