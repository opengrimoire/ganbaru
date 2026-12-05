import type { Translate } from "$lib/i18n/translator.svelte";
import { isPairingDisabled } from "$lib/sync/add-device-workflow";

/** The localized reason the app could not open after the welcome tour. */
export function formatWelcomeOpenError(cause: unknown, t: Translate): string {
  return isPairingDisabled(cause) ? t("vaultSetup.openFailedPairing") : t("vaultSetup.openFailed");
}
