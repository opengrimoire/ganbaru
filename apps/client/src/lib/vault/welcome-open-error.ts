import type { Translate } from "$lib/i18n/translator.svelte";
import { isLinkingDisabled } from "./handoff-workflow";

/** The localized reason the app could not open after the welcome tour. */
export function formatWelcomeOpenError(cause: unknown, t: Translate): string {
  return isLinkingDisabled(cause) ? t("vaultSetup.openFailedLinking") : t("vaultSetup.openFailed");
}
