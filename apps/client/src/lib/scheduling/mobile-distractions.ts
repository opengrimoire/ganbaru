import { invoke } from "@tauri-apps/api/core";
import { listDistractionsPhoneApps, type DistractionsPhoneApp } from "$lib/api/distractions";
import { translate } from "$lib/i18n/translator.svelte";

const PLUGIN_COMMAND = "plugin:ganbaru-mobile-distractions";

/** Send localized notification and overlay text. Rust owns rules, their publication, and accounting. */
export async function publishMobileDistractionsConfig(): Promise<void> {
  if (__GANBARU_BUILD_PLATFORM__ !== "android") return;
  await invoke("distractions_mobile_update_copy", {
    copy: {
      channelName: translate("settings.distractions.mobile.channelName"),
      channelDescription: translate("settings.distractions.mobile.channelDescription"),
      blockedMessage: translate("settings.distractions.mobile.blockedMessage"),
      limitMessage: translate("settings.distractions.mobile.limitMessage"),
    },
  });
}

export interface MobileDistractionsAccessStatus {
  usageAccess: boolean;
  accessibility: boolean;
}

export type MobileDistractionsAppCandidate = DistractionsPhoneApp;

/** Read whether Android has granted the two accesses required for app enforcement. */
export async function mobileDistractionsAccessStatus(): Promise<MobileDistractionsAccessStatus> {
  return await invoke<MobileDistractionsAccessStatus>(`${PLUGIN_COMMAND}|accessStatus`);
}

/** Open Android's Usage Access settings with an app-details fallback. */
export async function openMobileDistractionsUsageAccessSettings(): Promise<void> {
  await invoke(`${PLUGIN_COMMAND}|openUsageAccessSettings`);
}

/** Open Android's Accessibility settings with an app-details fallback. */
export async function openMobileDistractionsAccessibilitySettings(): Promise<void> {
  await invoke(`${PLUGIN_COMMAND}|openAccessibilitySettings`);
}

/**
 * List launchable Android applications that are safe to select for blocking: the phone's own on Android, and the
 * ones the phones in sync share anywhere else.
 */
export async function listMobileDistractionsApps(): Promise<MobileDistractionsAppCandidate[]> {
  if (__GANBARU_BUILD_PLATFORM__ !== "android") return await listDistractionsPhoneApps();
  return await invoke<MobileDistractionsAppCandidate[]>(`${PLUGIN_COMMAND}|listLaunchableApps`);
}

/** Consume a notification deep-link target captured by the Android plugin. */
export async function takeMobileDistractionsNotificationAction(): Promise<"mobile" | "limits" | null> {
  const result = await invoke<{ target: "mobile" | "limits" | null }>(
    `${PLUGIN_COMMAND}|takeNotificationAction`,
  );
  return result.target;
}
