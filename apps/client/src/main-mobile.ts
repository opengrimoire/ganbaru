import { Temporal } from "@js-temporal/polyfill";
import { mount, unmount } from "svelte";
import { ensureConfigLoaded, flushConfig, startConfigWindowSync } from "$lib/vault/config";
import { listenSyncApplied } from "$lib/api/sync";
import { startProfileImageFileSync } from "$lib/stores/profile-image-files.svelte";
import { startProjectPictureFileSync } from "$lib/stores/project-picture-files.svelte";
import {
  formatVaultError,
  getActiveVaultInfo,
  isLostVaultDatabaseError,
  type VaultInfo,
} from "$lib/vault/state";
import {
  getLocalization,
  initializeLocalizationFromConfig,
} from "$lib/i18n/translator.svelte";
import { DEFAULT_LANGUAGE_PREFERENCE } from "$lib/i18n/locales";
import {
  clearPreVaultLanguagePreference,
  readPreVaultLanguagePreference,
} from "$lib/i18n/pre-vault-language";
import { applyPlatformProfileToDocument } from "$lib/platform";
import { installModalKeyboardRouter } from "$lib/modal-focus";
import { installUndoShortcut } from "$lib/undo-shortcut";
import { installMobileScrollFades } from "$lib/utils/mobile-scroll-fade";
import { hydrateUserThemes } from "$lib/stores/theme.svelte";

(globalThis as unknown as { Temporal: typeof Temporal }).Temporal = Temporal;
applyPlatformProfileToDocument();
installModalKeyboardRouter();
installUndoShortcut();
installMobileScrollFades();
/** Starts system bar inset tracking before any screen mounts; the store loads in the chunk the app shell shares. */
const viewportTracking = import("$lib/stores/viewport.svelte").then((viewport) => viewport.initializeViewportTracking());

type MountedRoot = ReturnType<typeof mount>;
type MobileAppComponent = typeof import("./MobileApp.svelte").default;

function safeStorage(): Storage | undefined {
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}

function mountMobileApp(MobileApp: MobileAppComponent, target: HTMLElement): MountedRoot {
  return mount(MobileApp, { target });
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

/**
 * Mounts the startup error for a vault that could not open. Android keeps its one vault in private storage, so a
 * vault whose database is gone recovers by restoring one of its rollback copies in place or a backup file, which
 * replaces it as another vault and keeps its folder; nothing is removed.
 */
async function mountMobileVaultError(error: unknown) {
  const { default: MobileVaultErrorView } = await import(
    "$lib/components/mobile/MobileVaultErrorView.svelte"
  );
  const lostDatabase = isLostVaultDatabaseError(error);
  return mount(MobileVaultErrorView, {
    target: document.getElementById("app")!,
    props: {
      message: lostDatabase
        ? getLocalization().t("dataFolderError.lostDatabaseMobile")
        : formatVaultError(error, "startup"),
      offerRollbacks: lostDatabase,
      onRetry: () => window.location.reload(),
    },
  });
}

/** Starts counting the permission screens ahead for the onboarding's progress bar, which every screen of it shows. */
async function countOnboardingPermissions(): Promise<void> {
  try {
    const { loadOnboardingPermissionCount } = await import("$lib/mobile/onboarding-permissions.svelte");
    await loadOnboardingPermissionCount(safeStorage());
  } catch (error) {
    console.warn("Could not count the permission screens of the onboarding:", error);
  }
}

async function mountMobileVaultSetup(initialError: string | null) {
  void countOnboardingPermissions();
  const { default: MobileVaultSetupView } = await import(
    "$lib/components/mobile/MobileVaultSetupView.svelte"
  );
  return mount(MobileVaultSetupView, {
    target: document.getElementById("app")!,
    props: {
      initialError,
      onReady: (info: VaultInfo) => {
        void import("$lib/vault/welcome-tour")
          .then(({ markWelcomeTourPending }) => markWelcomeTourPending(safeStorage(), info.vaultId))
          .catch((error: unknown) => console.warn("Could not schedule the welcome tour:", error))
          .finally(() => window.location.reload());
      },
    },
  });
}

/**
 * Mounts the onboarding that follows vault setup, the add device screen, the feature tour, and then the access review,
 * whichever of them is still pending, and opens the app in place once it finishes.
 */
async function mountMobileSetupOnboarding(
  vaultId: string,
  pending: { tourPending: boolean; accessPending: boolean; addDevicePending: boolean },
) {
  void countOnboardingPermissions();
  const target = document.getElementById("app")!;
  const mobileAppModulePromise = import("./MobileApp.svelte");
  void mobileAppModulePromise.catch(() => undefined);
  const { default: MobileSetupOnboarding } = await import(
    "$lib/components/mobile/MobileSetupOnboarding.svelte"
  );
  let onboardingView: MountedRoot;
  let transitionPromise: Promise<void> | null = null;
  const openApp = (): Promise<void> => {
    if (transitionPromise) return transitionPromise;
    transitionPromise = mobileAppModulePromise
      .then(async ({ default: MobileApp }) => {
        await createDefaultsForNewVault();
        await unmount(onboardingView);
        mountMobileApp(MobileApp, target);
      })
      .catch((error: unknown) => {
        transitionPromise = null;
        throw error;
      });
    return transitionPromise;
  };
  onboardingView = mount(MobileSetupOnboarding, {
    target,
    props: {
      vaultId,
      ...pending,
      onComplete: openApp,
    },
  });
  return onboardingView;
}

/**
 * Requests the shell and the Calendar view it opens on, so their chunks load while the vault's language and themes are
 * read. Their modules read the config cache while they are evaluated, so the config must be loaded first. Only the
 * modules load here; nothing mounts until language and themes are applied.
 */
function requestShellModules(): Promise<typeof import("./MobileApp.svelte")> {
  const shell = import("./MobileApp.svelte");
  void shell.catch(() => undefined);
  void import("$lib/components/calendar/CalendarView.svelte").catch(() => undefined);
  return shell;
}

const appPromise = (async () => {
  const activeVaultRead = getActiveVaultInfo();
  void activeVaultRead.catch(() => undefined);
  // The config is read in the same round trip as the active vault. Without a vault the read fails and keeps nothing.
  void ensureConfigLoaded().catch(() => undefined);
  await viewportTracking;
  const preVaultPreference = readPreVaultLanguagePreference(safeStorage());
  await getLocalization().setLanguagePreference(
    preVaultPreference ?? DEFAULT_LANGUAGE_PREFERENCE,
    { persist: false },
  );

  let shellModule: Promise<typeof import("./MobileApp.svelte")>;
  try {
    const activeVault = await activeVaultRead;
    if (!activeVault) return mountMobileVaultSetup(null);
    await ensureConfigLoaded();
    // The shell's modules are evaluated once the active vault identity is set and its config is loaded.
    shellModule = requestShellModules();
    const onboardingModules = Promise.all([
      import("$lib/scheduling/mobile-background-execution"),
      import("$lib/sync/add-device-onboarding"),
      import("$lib/vault/welcome-tour"),
    ]);
    void onboardingModules.catch(() => undefined);
    startConfigWindowSync(listenSyncApplied);
    startProfileImageFileSync();
    startProjectPictureFileSync();
    await initializeLocalizationFromConfig();
    await applyPreVaultLanguagePreference();
    await hydrateUserThemes();
    const [
      { mobileFocusOnboardingCompleted },
      { addDeviceOnboardingCompleted },
      { adoptPendingWelcomeTour, welcomeTourPending },
    ] = await onboardingModules;
    adoptPendingWelcomeTour(safeStorage(), activeVault.vaultId);
    const tourPending = welcomeTourPending(safeStorage(), activeVault.vaultId);
    const accessPending = !mobileFocusOnboardingCompleted(safeStorage());
    const addDevicePending = !addDeviceOnboardingCompleted(safeStorage(), activeVault.vaultId);
    if (tourPending || accessPending || addDevicePending) {
      return mountMobileSetupOnboarding(activeVault.vaultId, { tourPending, accessPending, addDevicePending });
    }
  } catch (error) {
    console.error("Could not load the active vault:", error);
    return mountMobileVaultError(error);
  }

  const { default: MobileApp } = await shellModule;
  await createDefaultsForNewVault();
  return mountMobileApp(MobileApp, document.getElementById("app")!);
})();

void appPromise.catch((error: unknown) => {
  console.error("Failed to initialize the mobile application:", error);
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
