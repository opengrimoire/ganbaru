import { Temporal } from "@js-temporal/polyfill";
(globalThis as unknown as { Temporal: typeof Temporal }).Temporal = Temporal;
import { mount, tick, unmount } from "svelte";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ensureConfigLoaded, flushConfig, startConfigWindowSync } from "./lib/vault/config";
import { loadRetryingBusy } from "./lib/vault/busy-retry";
import { listenSyncApplied } from "./lib/api/sync";
import { startProfileImageFileSync } from "./lib/stores/profile-image-files.svelte";
import { startProjectPictureFileSync } from "./lib/stores/project-picture-files.svelte";
import { getActiveVaultInfo } from "./lib/vault/state";
import {
  getLocalization,
  initializeLocalizationFromConfig,
} from "./lib/i18n/translator.svelte";
import { DEFAULT_LANGUAGE_PREFERENCE } from "./lib/i18n/locales";
import {
  clearPreVaultLanguagePreference,
  readPreVaultLanguagePreference,
} from "./lib/i18n/pre-vault-language";
import { hydrateUserThemes } from "./lib/stores/theme.svelte";
import {
  parsePomodoroBlockedScreenState,
  pomodoroBlockedScreenPalette,
  pomodoroBlockedScreenStateFromOverlayKind,
  type PomodoroBlockedScreenState,
} from "./lib/pomodoro/blocked-screen";
import { applyPlatformProfileToDocument, preventOverwriteMode } from "./lib/platform";
import { installModalKeyboardRouter } from "./lib/modal-focus";
import { installUndoShortcut } from "./lib/undo-shortcut";
import { finishDesktopReadiness } from "./lib/windows/desktop-readiness";
import {
  DESKTOP_SHELL_BACKGROUND_TOKEN,
  readMountedRootBackground,
} from "./lib/themes/native-background";
import { pauseLaunch, resumeLaunch } from "$lib/stores/perf-log.svelte";
import { appRunRequested } from "$lib/benchmark/app-run/marker";
import { readBootBenchmarkState } from "$lib/benchmark/boot-state";

applyPlatformProfileToDocument();
preventOverwriteMode();
installModalKeyboardRouter();
installUndoShortcut();

interface BenchmarkBootProbe {
  vaultMode?: "user" | "benchmark";
  stage?: string;
  harnessVersion?: string;
  datasetVersion?: string;
  startedAt?: string;
  updatedAt?: string;
}

function pomodoroOverlayInitialStateFromLocation(): PomodoroBlockedScreenState {
  const params = new URLSearchParams(window.location.search);
  const screenState = params.get("screenState");
  if (screenState !== null) {
    return parsePomodoroBlockedScreenState(screenState);
  }
  return pomodoroBlockedScreenStateFromOverlayKind(params.get("overlayKind"));
}

function preparePomodoroOverlayDocument(): void {
  const { background } = pomodoroBlockedScreenPalette(
    pomodoroOverlayInitialStateFromLocation(),
  );
  const app = document.getElementById("app");
  document.documentElement.style.backgroundColor = background;
  document.body.style.backgroundColor = background;
  if (app) app.style.backgroundColor = background;
}

async function hasFreshBenchmarkResumeState(): Promise<boolean> {
  try {
    const {
      HARNESS_VERSION,
      DENSE_DATASET_VERSION,
      isBenchmarkPendingStage,
      isFreshBenchmarkPendingAge,
      isFreshBenchmarkTotalAge,
    } = await import("./lib/benchmark/types");
    const json = await readBootBenchmarkState();
    if (!json) return false;
    const parsed = JSON.parse(json) as BenchmarkBootProbe;
    return parsed.vaultMode === "benchmark"
      && isBenchmarkPendingStage(parsed.stage)
      && parsed.harnessVersion === HARNESS_VERSION
      && parsed.datasetVersion === DENSE_DATASET_VERSION
      && isFreshBenchmarkTotalAge(parsed)
      && isFreshBenchmarkPendingAge(parsed);
  } catch (err) {
    console.error("benchmark boot probe failed", err);
    return false;
  }
}

function safeStorage(): Storage | undefined {
  if (typeof window === "undefined") return undefined;
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}

async function applyPreVaultLanguagePreference(): Promise<void> {
  const storage = safeStorage();
  const preference = readPreVaultLanguagePreference(storage);
  if (!preference) return;
  const applied = await getLocalization().setLanguagePreference(preference);
  if (!applied) return;
  await flushConfig();
  clearPreVaultLanguagePreference(storage);
}

// Validate the active vault, hydrate preferences and themes, and prepare core
// workspace data before mounting App. Onboarding starts preparation while the
// pairing screen is visible and awaits it on Continue.
const appPromise = (async () => {
  const target = document.getElementById("app")!;
  const isMainWindow = getCurrentWindow().label === "main";
  type MountedRoot = ReturnType<typeof mount>;

  const preVaultPreference = readPreVaultLanguagePreference(safeStorage());
  await getLocalization().setLanguagePreference(
    preVaultPreference ?? DEFAULT_LANGUAGE_PREFERENCE,
    { persist: false },
  );

  const windowKind = new URLSearchParams(window.location.search).get("ganbaruWindow");
  if (windowKind === "pomodoroOverlay") {
    preparePomodoroOverlayDocument();
    const { default: PomodoroOverlayWindow } = await import(
      "$lib/components/pomodoro/PomodoroOverlayWindow.svelte"
    );
    return mount(PomodoroOverlayWindow, {
      target: document.getElementById("app")!,
    });
  }
  if (windowKind === "pomodoroOverlayBlocker") {
    preparePomodoroOverlayDocument();
    const { default: PomodoroOverlayBlocker } = await import(
      "$lib/components/pomodoro/PomodoroOverlayBlocker.svelte"
    );
    return mount(PomodoroOverlayBlocker, {
      target: document.getElementById("app")!,
    });
  }
  if (windowKind === "dictationStatus") {
    const { default: DictationStatusWindow } = await import(
      "$lib/components/dictation/DictationStatusWindow.svelte"
    );
    return mount(DictationStatusWindow, { target });
  }

  /** Shows that the vault database stayed busy, with a retry, and resolves when the user retries. */
  async function waitForBusyRetry(): Promise<void> {
    const { default: Notice } = await import("$lib/components/ui/Notice.svelte");
    await new Promise<void>((resolve) => {
      const notice = mount(Notice, {
        target,
        props: {
          message: getLocalization().t("vaultSetup.busy"),
          layout: "fill",
          onRetry: () => {
            void unmount(notice);
            resumeLaunch();
            resolve();
          },
        },
      });
      pauseLaunch();
    });
  }

  async function mountVaultSetupView(initialError: string | null) {
    const addDeviceOnboardingModulePromise = import(
      "$lib/components/sync/devices/AddDeviceOnboardingView.svelte"
    );
    void addDeviceOnboardingModulePromise.catch(() => undefined);
    const pairingQrModulePromise = import("$lib/components/sync/devices/PairingQrCode.svelte");
    void pairingQrModulePromise.catch(() => undefined);
    const { default: VaultSetupView } = await import(
      "$lib/components/vault/VaultSetupView.svelte"
    );
    let setupView: MountedRoot;
    setupView = mount(VaultSetupView, {
      target,
      props: {
        initialError,
        onReady: async (info, preferenceReady) => {
          const appRuntimeReady = preferenceReady.then(async () => {
            await ensureConfigLoaded();
            // The setup screens load the preferences store before any vault is open, so it still holds defaults.
            const { reloadSavedPreferences } = await import("./lib/stores/preferences.svelte");
            reloadSavedPreferences();
            startConfigWindowSync(listenSyncApplied);
            startProfileImageFileSync();
            startProjectPictureFileSync();
            await initializeLocalizationFromConfig();
            await applyPreVaultLanguagePreference();
            await hydrateUserThemes();
          });
          void appRuntimeReady.catch(() => undefined);
          // A vault re-picked to recover from a startup error was already in use, so only a new one shows the tour then.
          if (initialError === null || info.created) {
            const { markWelcomeTourPending } = await import("./lib/vault/welcome-tour");
            markWelcomeTourPending(safeStorage(), info.vaultId);
          }
          await mountAddDeviceOnboarding(info.vaultId, setupView, appRuntimeReady);
        },
      },
    });
    pauseLaunch();
    return setupView;
  }

  /**
   * Starts preparing the workspace App opens with while a first-use screen shows, and returns how to open App in place
   * of the screen then: it waits for that preparation, retrying it if it failed, and opens App only once. App is
   * requested once `appRuntimeReady` loaded the config, because its modules read the config cache while they are
   * evaluated.
   */
  function startDesktopAppOpening(appRuntimeReady: Promise<void>): (currentView?: MountedRoot) => Promise<MountedRoot> {
    const appModulePromise = appRuntimeReady.then(() => import("./App.svelte"));
    void appModulePromise.catch(() => undefined);
    const prepareWorkspace = async () => {
      await appRuntimeReady;
      if (!isMainWindow) return;
      const { prepareDesktopWorkspace } = await import("./lib/windows/desktop-workspace-readiness");
      await prepareDesktopWorkspace();
    };
    const workspacePreparation = prepareWorkspace();
    void workspacePreparation.catch((error: unknown) => {
      console.warn("Desktop workspace preparation failed:", error);
    });
    let opening: Promise<MountedRoot> | null = null;
    return (currentView) => {
      if (opening) return opening;
      resumeLaunch();
      opening = Promise.all([appModulePromise, workspacePreparation.catch(prepareWorkspace)])
        .then(async ([{ default: App }]) => {
          await createDefaultsForNewVault();
          if (currentView) await unmount(currentView);
          return mount(App, { target });
        })
        .catch((error: unknown) => {
          opening = null;
          // The first-use screen stays for another try.
          if (currentView) pauseLaunch();
          throw error;
        });
      return opening;
    };
  }

  let welcomeTourModules: Promise<
    [typeof import("$lib/components/vault/VaultWelcomeTourView.svelte"), typeof import("./lib/vault/welcome-tour")]
  > | null = null;

  /** Loads the feature tour once, so a screen before it can start the load and leave for the tour without waiting. */
  function loadWelcomeTourModules() {
    welcomeTourModules ??= Promise.all([
      import("$lib/components/vault/VaultWelcomeTourView.svelte"),
      import("./lib/vault/welcome-tour"),
    ]).catch((error: unknown) => {
      welcomeTourModules = null;
      throw error;
    });
    return welcomeTourModules;
  }

  /** Replaces `currentView` with the feature tour of `vaultId`, whose last screen opens App through `openApp`. */
  async function mountWelcomeTour(
    vaultId: string,
    openApp: (currentView?: MountedRoot) => Promise<MountedRoot>,
    currentView?: MountedRoot,
  ) {
    const [{ default: VaultWelcomeTourView }, { completeWelcomeTour }] = await loadWelcomeTourModules();
    if (currentView) await unmount(currentView);
    let tourView: MountedRoot;
    tourView = mount(VaultWelcomeTourView, {
      target,
      props: {
        onComplete: async () => {
          await openApp(tourView);
          completeWelcomeTour(safeStorage(), vaultId);
        },
      },
    });
    pauseLaunch();
    return tourView;
  }

  /**
   * Leaves the add device screen for the vault active by then: the feature tour when it is pending for that vault,
   * carried over from `setupVaultId` if a synced copy replaced it, and App otherwise.
   */
  async function continueAfterAddDevice(
    setupVaultId: string,
    activeVaultId: string,
    openApp: (currentView?: MountedRoot) => Promise<MountedRoot>,
    currentView?: MountedRoot,
  ): Promise<MountedRoot> {
    const { carryWelcomeTour, welcomeTourPending } = await import("./lib/vault/welcome-tour");
    const storage = safeStorage();
    carryWelcomeTour(storage, setupVaultId, activeVaultId);
    return welcomeTourPending(storage, activeVaultId)
      ? mountWelcomeTour(activeVaultId, openApp, currentView)
      : openApp(currentView);
  }

  async function mountAddDeviceOnboarding(
    vaultId: string,
    currentView?: MountedRoot,
    appRuntimeReady: Promise<void> = Promise.resolve(),
  ) {
    // Start data preparation while pairing is visible; keep failures retryable on Continue.
    const openApp = startDesktopAppOpening(appRuntimeReady);
    const { welcomeTourPending } = await import("./lib/vault/welcome-tour");
    if (welcomeTourPending(safeStorage(), vaultId)) void loadWelcomeTourModules().catch(() => undefined);
    const [{ default: AddDeviceOnboardingView }, syncDevicesApi] = await Promise.all([
      import("$lib/components/sync/devices/AddDeviceOnboardingView.svelte"),
      import("$lib/api/sync-devices"),
      import("$lib/components/sync/devices/PairingQrCode.svelte"),
    ]);
    const initialStatus = await syncDevicesApi.readPairingStatus().catch((error: unknown) => {
      console.warn("Device pairing is unavailable; skipping the add device step:", error);
      return null;
    });
    if (!initialStatus) {
      // Pairing can be disabled for this run; Settings explains it, and startup must continue.
      return continueAfterAddDevice(vaultId, vaultId, openApp, currentView);
    }
    const initialInvitation = initialStatus.enrolled
      ? null
      : await syncDevicesApi.createPairingInvitation();

    if (currentView) await unmount(currentView);

    let onboardingView: MountedRoot;
    onboardingView = mount(AddDeviceOnboardingView, {
      target,
      props: {
        vaultId,
        initialInvitation,
        initialStatus,
        onComplete: async (activeVaultId: string) => {
          await continueAfterAddDevice(vaultId, activeVaultId, openApp, onboardingView);
        },
      },
    });
    pauseLaunch();
    return onboardingView;
  }

  let benchmarkResumePending = false;
  let appModule: Promise<typeof import("./App.svelte")>;
  try {
    // The config is read in the same round trip as the active vault. Without a vault the read fails and keeps nothing.
    void ensureConfigLoaded().catch(() => undefined);
    const activeVault = await getActiveVaultInfo();
    if (!activeVault) {
      return await mountVaultSetupView(null);
    }
    // A busy database leaves the vault fine, so it is retried here instead of opening setup.
    await loadRetryingBusy(ensureConfigLoaded, waitForBusyRetry);
    // The shell's chunk loads while the vault's language and themes are read, and mounts only after those are applied.
    // Its modules read the config cache while they are evaluated, so it is requested once the config is loaded.
    appModule = import("./App.svelte");
    void appModule.catch(() => undefined);
    startConfigWindowSync(listenSyncApplied);
    startProfileImageFileSync();
    startProjectPictureFileSync();
    await initializeLocalizationFromConfig();
    await applyPreVaultLanguagePreference();
    benchmarkResumePending = await hasFreshBenchmarkResumeState();
    if (!benchmarkResumePending) {
      await hydrateUserThemes();
    }
    // A measured app run opens its vault the way a returning user does, so first-use screens never stand in front of
    // the shell it measures.
    if (!benchmarkResumePending && !appRunRequested()) {
      const { addDeviceOnboardingCompleted } = await import(
        "./lib/sync/add-device-onboarding"
      );
      if (!addDeviceOnboardingCompleted(safeStorage(), activeVault.vaultId)) {
        return await mountAddDeviceOnboarding(activeVault.vaultId);
      }
      const { welcomeTourPending } = await import("./lib/vault/welcome-tour");
      if (welcomeTourPending(safeStorage(), activeVault.vaultId)) {
        return await mountWelcomeTour(activeVault.vaultId, startDesktopAppOpening(Promise.resolve()));
      }
    }
  } catch (err) {
    console.warn("Could not load the active vault:", err);
    // VaultSetupView matches this native text to a localized message and never shows it.
    const vaultError = err instanceof Error ? err.message : String(err);
    return await mountVaultSetupView(vaultError);
  }

  const { default: App } = await appModule;
  if (!benchmarkResumePending && isMainWindow) {
    const { prepareDesktopWorkspace } = await import("./lib/windows/desktop-workspace-readiness");
    await prepareDesktopWorkspace().catch((error: unknown) => {
      // Mount the shell's error and retry surfaces if a workspace read fails.
      console.error("Desktop workspace preparation failed:", error);
    });
  }
  await createDefaultsForNewVault();
  return mount(App, {
    target,
  });
})();

void finishDesktopReadiness({
  mounted: appPromise,
  flushUpdates: tick,
  document,
  revealMainWindow: getCurrentWindow().label === "main"
    ? () => {
      const background = readMountedRootBackground(
        document.getElementById("app")!,
        DESKTOP_SHELL_BACKGROUND_TOKEN,
      );
      return invoke<void>("reveal_main_window", {
        background: background ? [background.r, background.g, background.b] : null,
      });
    }
    : null,
  onError: (error) => {
    console.error("Failed to reveal the initialized main window:", error);
  },
});

export default appPromise;

/** Creates the default tags and playlists in the active vault if it was just created, without stopping startup when that fails. */
async function createDefaultsForNewVault(): Promise<void> {
  try {
    const { createPendingNewVaultDefaults } = await import("$lib/vault/new-vault-defaults-runtime");
    await createPendingNewVaultDefaults();
  } catch (error) {
    console.warn("Could not create the default content of the new vault:", error);
  }
}
