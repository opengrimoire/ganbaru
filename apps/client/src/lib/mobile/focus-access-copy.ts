import type { Translate } from "$lib/i18n/translator.svelte";
import { focusAccessSensitive, type FocusAccessStep } from "./focus-access-steps";

/** Why a step's access matters and what stops working without it. */
export function focusAccessBody(t: Translate, step: FocusAccessStep, appLabel: string): string {
  switch (step) {
    case "notifications": return t("mobile.focusOnboarding.notificationsBody", appLabel);
    case "exact-alarm": return t("mobile.focusOnboarding.exactAlarmBody");
    case "autostart": return t("mobile.focusOnboarding.autostartBody", appLabel);
    case "battery": return t("mobile.focusOnboarding.batteryBody", appLabel);
    case "usage-access": return t("mobile.focusOnboarding.usageAccessBody", appLabel);
    case "app-blocking": return t("mobile.focusOnboarding.appBlockingBody", appLabel);
  }
}

/** What sensitive access lets Ganbaru see, what it never sees, and where the data stays; empty for other steps. */
export function focusAccessDisclosure(t: Translate, step: FocusAccessStep): string[] {
  if (!focusAccessSensitive(step)) return [];
  const boundary = step === "usage-access"
    ? [t("mobile.focusOnboarding.usageAccessSees"), t("mobile.focusOnboarding.usageAccessNeverSees")]
    : [t("mobile.focusOnboarding.appBlockingSees"), t("mobile.focusOnboarding.appBlockingNeverSees")];
  return [...boundary, t("mobile.focusOnboarding.privacyPoint")];
}
