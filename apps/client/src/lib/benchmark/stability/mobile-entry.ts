/**
 * Entry of the stability probe's Android build, which `vite.probe.config.ts` puts in place of
 * `src/main-mobile.ts`. The window's page shows itself and hosts a phone-sized frame of the same
 * build; the frame starts the Android shell and probes it. No app build contains it.
 */
import { invoke } from "@tauri-apps/api/core";
import { completeMobileFocusOnboarding } from "$lib/scheduling/mobile-background-execution";
import { completeAddDeviceOnboarding } from "$lib/sync/add-device-onboarding";
import { androidCommandHandlers } from "../bench-kit/android-commands";
import type { IpcHandler } from "../bench-kit/ipc";
import { startClockAt } from "./clock";
import { loadProbeConfig, startEntry } from "./config";
import { startLaunchProbe } from "./launch";
import { connectFrame, rejectedCommands } from "./mobile-bridge";
import { mobileSurfaces } from "./mobile-surfaces";
import { runStabilityProbe } from "./run";

/** A common Android phone in CSS pixels. */
const PHONE_SIZE = { width: 360, height: 760 };

/**
 * Commands the desktop backend does not register or takes in its own shape, which the Android
 * shell sends; none of them changes what the shell draws.
 */
const mobileOnlyCommands: Record<string, IpcHandler> = {
  view_snapshot: () => null,
  sync_set_foreground: () => null,
  focus_notification_copy: () => null,
  music_soundscape_watch: () => null,
};

async function hostPhone(): Promise<void> {
  const frame = document.createElement("iframe");
  Object.assign(frame.style, {
    position: "fixed", left: "0", top: "0", border: "0",
    width: `${PHONE_SIZE.width}px`, height: `${PHONE_SIZE.height}px`,
  });
  await invoke("reveal_main_window");
  frame.src = location.href;
  document.body.replaceChildren(frame);
}

async function startPhone(): Promise<unknown> {
  const { startAt } = await loadProbeConfig();
  startClockAt(startAt);
  const handlers: Record<string, IpcHandler> = { ...androidCommandHandlers(""), ...mobileOnlyCommands };
  connectFrame(handlers);
  const vault = await invoke<{ vaultId: string } | null>("vault_active_info");
  if (!vault) throw new Error("the probed app has no vault open");
  Object.assign(handlers, androidCommandHandlers(vault.vaultId));
  completeMobileFocusOnboarding(localStorage);
  completeAddDeviceOnboarding(localStorage, vault.vaultId);
  startLaunchProbe(".mobile-app-shell");
  const { default: app } = await import("../../../main-mobile");
  const mounted = await app;
  void runStabilityProbe("mobile:launch", mobileSurfaces, () => ({ rejectedCommands: rejectedCommands() }));
  return mounted;
}

export default startEntry<unknown>(window.parent === window ? hostPhone : startPhone);
