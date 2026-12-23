<script lang="ts">
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Check from "@lucide/svelte/icons/check";
  import CircleMinus from "@lucide/svelte/icons/circle-minus";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Network from "@lucide/svelte/icons/network";
  import Plus from "@lucide/svelte/icons/plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RefreshCwOff from "@lucide/svelte/icons/refresh-cw-off";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Settings from "@lucide/svelte/icons/settings";
  import { onMount, untrack } from "svelte";
  import { fitWidthToScroller } from "$lib/utils/fit-to-scroller";
  import { getSyncServerStatus, resetSyncState, type SyncAuthorityDevice, type SyncServerView } from "$lib/api/sync";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { cn } from "$lib/utils";
  import { syncHalt } from "$lib/sync/halt";
  import {
    cancelDesktopBundleReceive,
    createPairingInvitation,
    getCachedPairingStatus,
    grantDesktopNetworkAccess,
    enrollWithDesktop,
    readEnrollmentCode,
    readSuggestedDeviceName,
    getCachedSuggestedDeviceName,
    readPairingStatus,
    pickJoinFolder,
    recoverLocalVaultCopy,
    requestVaultBootstrap,
    resetJoinFolder,
    respondToEnrollment,
    revokeDesktopNetworkAccess,
    removeEnrolledDevice,
    type PairingInvitation,
    type PairingStatus,
    type DesktopNetworkAccess,
    type EnrolledDevice,
    type PendingEnrollment,
  } from "$lib/api/sync-devices";
  import DeviceAvatar, { SETTINGS_ROW_AVATAR_SIZE } from "$lib/components/updates/DeviceAvatar.svelte";
  import type { OtherDeviceKind } from "$lib/components/updates/updates-control";
  import { deviceNames } from "$lib/sync/device-names.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import SwitchField from "$lib/components/ui/SwitchField.svelte";
  import SyncRecoveryKitSetup from "$lib/components/sync/SyncRecoveryKitSetup.svelte";
  import SyncDevicesList from "$lib/components/sync/SyncDevicesList.svelte";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import { SETTINGS_PRIMARY_BUTTON_CLASS, SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import { getSync } from "$lib/stores/sync.svelte";
  import { getSyncAuthorityState } from "$lib/stores/sync-authority.svelte";
  import { type SyncAuthorityContext, syncAuthorityDeviceName, syncSortedDevices } from "$lib/sync/authority";
  import { canRequestSync, syncDeviceGivenName, syncDeviceUnreachableSince, syncDeviceVersion, syncShortTimestamp, syncWarnings } from "$lib/sync/status";
  import SyncWarningAvatar from "$lib/components/sync/SyncWarningAvatar.svelte";
  import SyncServer from "$lib/components/sync/SyncServer.svelte";
  import SyncSection from "$lib/components/sync/SyncSection.svelte";
  import {
    deviceJoinStage,
    formatSyncDeviceError,
    formatPairingCodeError,
    hasNewEnrolledDevice,
    invitationBaseline,
    type InvitationBaseline,
  } from "$lib/sync/add-device-workflow";
  import EnrollmentApproval from "./EnrollmentApproval.svelte";
  import DeviceJoinModal from "./DeviceJoinModal.svelte";
  import ConnectSourceTabs from "./ConnectSourceTabs.svelte";
  import NumberedStep, { stepCenteredBlockClass } from "$lib/components/ui/NumberedStep.svelte";
  import ConnectSteps, { type ConnectSource } from "./ConnectSteps.svelte";
  import type { ConnectDialogSource } from "./ConnectDialog.svelte";
  import SettingsPath from "$lib/components/settings/SettingsPath.svelte";
  import {
    devicesPanelBusy,
    devicesPanelInviting,
    initialDevicesPanelActivity,
    transitionDevicesPanelActivity,
    type DevicesPanelAction,
    type DevicesPanelActivity,
    type DevicesPanelConfirmation,
  } from "./devices-panel-activity";


  /** How long onboarding waits for an approved device to appear before it shows a new code. */
  const APPROVED_ENROLLMENT_SETTLE_ATTEMPTS = 20;
  const APPROVED_ENROLLMENT_SETTLE_INTERVAL_MS = 500;

  let {
    platform,
    presentation = "settings",
    initialInvitation = null,
    initialStatus = null,
    bootstrapReplicaOnEnroll = false,
    onActivated,
    onStatusChange,
    onOpenDataSettings,
    onContinue,
  }: {
    platform: "desktop" | "android";
    presentation?: "settings" | "onboarding" | "control";
    initialInvitation?: PairingInvitation | null;
    initialStatus?: PairingStatus | null;
    bootstrapReplicaOnEnroll?: boolean;
    onActivated?: () => void;
    onStatusChange?: (status: PairingStatus) => void;
    onOpenDataSettings?: () => void;
    /** Leaves onboarding once the user confirms the device that was added. */
    onContinue?: () => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const desktopQrAvailable = __GANBARU_BUILD_PLATFORM__ !== "android";
  /** Whether this is the desktop welcome screen, whose title matches the other welcome screens and whose QR code fits the window. */
  const welcomeScreen = untrack(() => presentation === "onboarding" && platform === "desktop");
  /** The QR code on the desktop welcome screen grows up to the largest size and shrinks to fit, never below one phones still scan. */
  const QR_FIT_BOUNDS = { min: 176, max: 384 };
  /** The QR code view, loaded with the onboarding so the code arrives with its panel instead of after it. */
  let PairingQrCode = $state<typeof import("./PairingQrCode.svelte").default | null>(null);
  /** Whether the onboarding still waits for the QR code view, so the phone steps appear with their code. */
  let qrViewLoading = $state(untrack(() => presentation === "onboarding" && platform === "desktop" && desktopQrAvailable));
  let status = $state<PairingStatus | null>(
    untrack(() => initialStatus ?? getCachedPairingStatus() ?? null),
  );
  /** The name the operating system gives this device, which names it until it has one of its own; the sync control reads it ahead. */
  let systemDeviceName = $state<string | null>(getCachedSuggestedDeviceName() ?? null);
  /** The vault's server, listed with the devices in the sync control. */
  let server = $state<SyncServerView | null>(null);
  /** Whether this device may manage the server, as the sync section reads it. */
  let canManageServer = $state(false);
  /**
   * Keeps the unsynced view while a server is added to a vault that syncs with nothing. The add turns sync on before
   * it finishes and off again if it fails, and the sections around the form must not change under it.
   */
  let holdUnsynced = $state(false);
  const syncing = $derived(!holdUnsynced && status !== null && (status.enrolled || status.serverSync));
  let invitation = $state<PairingInvitation | null>(untrack(() => initialInvitation));
  /** What this computer knew when it showed its latest code, or null before the first one. */
  let invited = $state.raw<InvitationBaseline | null>(
    untrack(() => (initialInvitation ? invitationBaseline(status) : null)),
  );
  /**
   * The open Connect dialog of Settings and its first tab. `forRequest` marks a dialog opened only to answer a
   * device that asked to join, which closes again once that request ends.
   */
  let addDialog = $state<{ source: ConnectDialogSource; forRequest: boolean } | null>(null);
  /** Whether the phone steps show the pairing QR code or its text code to paste on the phone. */
  let phoneCodeView = $state<"qr" | "code">("qr");
  /**
   * Where this device gets a vault: on desktop a phone can scan this computer's code, while a phone
   * always joins another computer or a server, since two phones cannot pair directly.
   */
  let onboardingSource = $state<"phone" | ConnectSource>(untrack(() => platform === "android" ? "computer" : "phone"));
  let onboardingServerBusy = $state(false);
  let onboardingSteps = $state<{ focusField: () => Promise<void> } | null>(null);
  let activity = $state<DevicesPanelActivity>(untrack(() => initialDevicesPanelActivity(status !== null)));
  let activityRequest = 0;
  const busy = $derived(devicesPanelBusy(activity));
  /** Whether a pairing invitation is being created, even while another action runs beside it. */
  const inviting = $derived(devicesPanelInviting(activity));
  let statusRefreshing = false;
  let notice = $state<string | null>(null);
  let error = $state<string | null>(null);
  let codeError = $state<string | null>(null);
  let networkError = $state<string | null>(null);
  let approvalError = $state<string | null>(null);
  /** The device approved from onboarding, which the join modal names until it finishes enrolling. */
  let approvedDevice = $state<PendingEnrollment | null>(null);
  /**
   * Where the onboarding join modal stands once the other device answered, or null before. The modal covers the add device
   * screen from then on, so the screen never changes under the user.
   */
  const joinStage = $derived(
    presentation === "onboarding" && status
      ? deviceJoinStage({
        status,
        invited,
        approved: approvedDevice !== null,
        copiesOnEnroll: bootstrapReplicaOnEnroll,
        copyError: busy === null ? error : null,
      })
      : null,
  );
  /** The device the join modal names: the one that finished, else the approved one, else the only other device. */
  const joinDeviceLabel = $derived.by<string>(() => {
    const addedId = joinStage?.kind === "added" ? joinStage.deviceId : null;
    return status?.devices.find((device) => device.deviceId === addedId)?.label
      ?? approvedDevice?.deviceLabel
      ?? status?.peerLabel
      ?? t(platform === "android" ? "syncDevices.desktopDevice" : "syncDevices.androidDevice");
  });
  let enrollmentCode = $state<string | null>(null);
  let confirmation = $state<DevicesPanelConfirmation | null>(null);
  /** The folder chosen for the first copy of the synced vault on this computer; null uses the default. */
  let joinFolder = $state<string | null>(null);
  let networkAccess = $state<DesktopNetworkAccess | null>(
    untrack(() => initialInvitation?.networkAccess ?? status?.networkAccess ?? null),
  );
  let networkStepsVisible = $state(
    untrack(() => {
      const state = initialInvitation?.networkAccess?.state ?? status?.networkAccess?.state;
      return state === "authorizationRequired"
        || state === "manualActionRequired"
        || state === "networkConfirmationRequired";
    }),
  );

  const buttonClass = SETTINGS_SECONDARY_BUTTON_CLASS;
  const primaryButtonClass = SETTINGS_PRIMARY_BUTTON_CLASS;
  /** A row action of the title bar panel, highlighted inside the panel padding like the Focus menu rows. */
  const controlButtonClass = "menu-item min-w-0 justify-between gap-4 overflow-hidden";
  const onboardingSources = $derived<{ id: "phone" | ConnectSource; label: string; lead?: string }[]>(
    platform === "android"
      ? [
          { id: "computer", label: t("syncDevices.connectTabs.phoneComputer") },
          { id: "server", label: t("syncDevices.connectTabs.phoneServer"), lead: t("syncDevices.connectTabs.phoneServerLead") },
        ]
      : [
          { id: "phone", label: t("syncDevices.connectTabs.phone") },
          { id: "computer", label: t("syncDevices.connectTabs.computer") },
          { id: "server", label: t("syncDevices.connectTabs.server") },
        ],
  );
  /** Whether a connection is running, which keeps the onboarding on its current source. */
  const onboardingConnectBusy = $derived(busy === "status" || busy === "pair" || onboardingServerBusy);
  const desktopNetworkAccessSetting = $derived(
    presentation === "settings"
      && platform === "desktop"
      && __GANBARU_BUILD_PLATFORM__ === "linux"
      && networkAccess !== null,
  );
  const controlsBusy = $derived(
    busy !== null && !(presentation === "settings" && busy === "invite"),
  );
  const networkAccessEnabled = $derived(
    !desktopNetworkAccessSetting
      || networkAccess?.state === "granted"
      || networkAccess?.state === "notRequired",
  );
  /** Whether the Connect dialog has started adding a server, which keeps its tab until the dialog closes. */
  let serverAddOpen = $state(false);
  /**
   * The tabs of the Connect dialog: a phone or another computer when this computer can invite one, and a server
   * while the vault has none and this computer may add one.
   */
  const addSources = $derived<ConnectDialogSource[]>([
    ...(status?.canInvite ? (["phone", "computer"] as const) : status?.enrolled === false ? (["computer"] as const) : []),
    ...((server === null && (!syncing || canManageServer)) || serverAddOpen ? (["server"] as const) : []),
  ]);
  const sync = getSync();
  const authorityState = getSyncAuthorityState();
  /** How long a finished Sync now shows its check before the row reads Sync now again. */
  const SYNC_NOW_DONE_MS = 2_000;
  /** The Sync now row's request: one in flight, just finished, or failed to start. */
  let syncNowRequest = $state<"idle" | "requesting" | "done" | "failed">("idle");
  $effect(() => {
    if (syncNowRequest !== "done") return;
    const timer = setTimeout(() => { syncNowRequest = "idle"; }, SYNC_NOW_DONE_MS);
    return () => clearTimeout(timer);
  });

  async function requestSyncNow(): Promise<void> {
    syncNowRequest = "requesting";
    try {
      const ended = await sync.requestSync();
      syncNowRequest = ended === "idle" ? "done" : "idle";
    } catch (cause: unknown) {
      console.warn("sync request failed", cause);
      syncNowRequest = "failed";
    }
  }
  let pauseBusy = $state(false);
  let pauseError = $state<string | null>(null);
  $effect(() => {
    if (presentation === "settings" && syncing) return sync.subscribe();
  });
  /** Sync paused, or this computer closed to its devices with no server, which dims every sync row but the switches and the recovery kit. */
  const halted = $derived(
    presentation === "settings"
      && syncHalt({
        syncing: syncing && sync.status.state !== "off",
        paused: sync.status.paused,
        networkAccess: desktopNetworkAccessSetting ? networkAccess?.state ?? null : null,
        hasServer: server !== null,
      }) !== null,
  );
  // The title bar control names the enrolled devices as Settings does, so it keeps their state current while it shows.
  $effect(() => {
    if (presentation === "control" && syncing) return authorityState.subscribe();
  });
  /** The enrolled devices and what this one may do with them, once the vault syncs and they loaded. */
  const authorityContext = $derived<SyncAuthorityContext | null>(
    syncing && sync.status.state !== "off" && authorityState.authority
      ? {
        authority: authorityState.authority,
        statusRole: sync.status.role,
        mobileLayout: platform === "android",
        anchorUnreachableSinceMs: sync.status.anchorUnreachableSinceMs,
      }
      : null,
  );
  /** Whether the anchor server is an enrolled device in the list, which then shows its connection too. */
  const serverListed = $derived(
    server?.mode === "anchor"
      && (authorityContext?.authority.devices.some((entry) => entry.kind === "server" && entry.removedRevision === null) ?? false),
  );
  /** The enrolled devices the sync device list does not show already; the control lists every one. */
  const shownDevices = $derived(
    (status?.devices ?? []).filter((device) =>
      presentation !== "settings"
      || !authorityContext?.authority.devices.some((entry) => entry.device.deviceId === device.deviceId)),
  );

  /** The avatar of an enrolled device; a device of unknown kind shows as a computer. */
  function enrolledDeviceAvatarKind(device: EnrolledDevice): OtherDeviceKind {
    return device.kind === "phone" ? "phone" : "desktop";
  }

  /** The kind of an enrolled device in words. */
  function enrolledDeviceKindLabel(device: EnrolledDevice): string {
    return device.kind === "phone" ? t("syncDevices.androidDevice") : t("syncDevices.desktopDevice");
  }

  /** The name the user gave an enrolled device, else its enrolled label, else its kind. */
  function enrolledDeviceName(device: EnrolledDevice): string {
    return deviceNames()[device.deviceId] ?? device.label ?? enrolledDeviceKindLabel(device);
  }

  /** The line under an enrolled device name: the version it last reported, else nothing, since the avatar shows its kind. */
  function enrolledDeviceDetail(device: EnrolledDevice): string {
    const build = sync.status.builds.devices.find((entry) => entry.device.deviceId === device.deviceId);
    return build ? listedDetail(build.appVersion, enrolledDeviceUnreachableSince(device)) : "";
  }

  /** When an enrolled device that stopped answering last answered, or null. */
  function enrolledDeviceUnreachableSince(device: EnrolledDevice): number | null {
    const build = sync.status.builds.devices.find((entry) => entry.device.deviceId === device.deviceId);
    return build ? syncDeviceUnreachableSince(sync.status, build.device) : null;
  }

  /** The line under the server name: the version the anchor or relay last reported, else that it is synced. */
  const serverDetail = $derived.by(() => {
    const version = server?.mode === "anchor"
      ? sync.status.builds.devices.find((entry) => entry.platform === "server")?.appVersion
      : sync.status.builds.relay?.version;
    return version ? t("syncDevices.versionDetail", version) : t("syncDevices.syncedDetail");
  });

  /** A device as the title bar control lists it. */
  interface ListedDevice {
    id: string;
    kind: OtherDeviceKind;
    name: string;
    detail: string;
    /** When an unreachable device last answered, or null while it answers or nothing tells. */
    unreachableSince: number | null;
  }

  /** Lists an enrolled device the way the authority list in Settings names it. */
  /** This device by the name given to it, else by the name its system gives it, else as this device. */
  function ownDeviceName(given: string | null): string {
    const name = given ?? systemDeviceName;
    return name ? t("sync.authority.ownDeviceName", name) : t("sync.authority.thisDevice");
  }

  /** An enrolled device by name; this device without a name of its own takes the system name. */
  function authorityDeviceName(entry: SyncAuthorityDevice): string {
    return entry.device.ownDevice ? ownDeviceName(syncDeviceGivenName(entry.device)) : syncAuthorityDeviceName(t, entry);
  }

  function authorityListedDevice(entry: SyncAuthorityDevice): ListedDevice {
    const version = syncDeviceVersion(sync.status, entry.device);
    const unreachableSince = syncDeviceUnreachableSince(sync.status, entry.device);
    return {
      id: entry.device.deviceId,
      kind: entry.kind === "server" ? "server" : entry.kind === "mobile" ? "phone" : "desktop",
      name: authorityDeviceName(entry),
      detail: version ? listedDetail(version, unreachableSince) : "",
      unreachableSince,
    };
  }

  /** The line under a listed device: its version, then when it last answered while it is unreachable. */
  function listedDetail(version: string, unreachableSince: number | null): string {
    const versionDetail = t("syncDevices.versionDetail", version);
    return unreachableSince === null ? versionDetail : [versionDetail, syncShortTimestamp(unreachableSince)].join(" · ");
  }

  /** Sync warnings, which the title bar control lists above the devices. */
  const warnings = $derived(syncWarnings(t, sync.status));

  /**
   * Every device of the vault for the title bar control, this one included, in the order Settings lists them:
   * computers, then phones, then servers. Before the enrolled devices load it falls back to the pairing status.
   */
  const controlDevices = $derived.by<ListedDevice[]>(() => {
    if (presentation !== "control" || !status) return [];
    const relay: ListedDevice[] = server?.mode === "relay"
      ? [{ id: "relay", kind: "relay", name: t("syncDevices.relayServer"), detail: serverDetail, unreachableSince: null }]
      : [];
    if (authorityContext) {
      const live = authorityContext.authority.devices.filter((entry) => entry.removedRevision === null);
      const listed = syncSortedDevices(live, authorityDeviceName, localization.locale)
        .map(authorityListedDevice);
      const anchor: ListedDevice[] = server?.mode === "anchor" && !live.some((entry) => entry.kind === "server")
        ? [{ id: "anchor", kind: "server", name: t("syncDevices.anchorServer"), detail: serverDetail, unreachableSince: null }]
        : [];
      return [...listed, ...anchor, ...relay];
    }
    const ownGiven = deviceNames()[status.deviceId] ?? null;
    const ownVersion = sync.status.builds.thisDevice?.appVersion;
    const own: ListedDevice = {
      id: status.deviceId,
      kind: platform === "android" ? "phone" : "desktop",
      name: ownDeviceName(ownGiven),
      detail: ownVersion ? t("syncDevices.versionDetail", ownVersion) : "",
      unreachableSince: null,
    };
    const others = shownDevices
      .filter((device) => device.deviceId !== status?.deviceId)
      .map((device): ListedDevice => ({
        id: device.deviceId,
        kind: enrolledDeviceAvatarKind(device),
        name: enrolledDeviceName(device),
        detail: enrolledDeviceDetail(device),
        unreachableSince: enrolledDeviceUnreachableSince(device),
      }));
    const ordered = [own, ...others].sort((left, right) => Number(left.kind === "phone") - Number(right.kind === "phone"));
    const anchor: ListedDevice[] = server?.mode === "anchor"
      ? [{ id: "anchor", kind: "server", name: t("syncDevices.anchorServer"), detail: serverDetail, unreachableSince: null }]
      : [];
    return [...ordered, ...anchor, ...relay];
  });
  const pairingDisabled = $derived(
    presentation === "settings" && status !== null && status.enrolled && status.canInvite && !networkAccessEnabled,
  );
  const networkAccessDescription = $derived(
    networkAccess?.state === "notRequired"
      ? t("syncDevices.networkAccessNotRequired")
      : networkAccess?.state === "manualActionRequired"
        ? t("syncDevices.networkAccessManual")
        : networkAccess?.state === "networkConfirmationRequired"
          ? t("syncDevices.networkAccessNetworkConfirmation")
          : t("syncDevices.networkAccessAllowed"),
  );
  const isCoordinatorClient = $derived(status?.coordinatorEndpoint != null);
  /** An enrolled device that has not copied the synced vault yet offers that first copy. */
  const firstCopyPending = $derived(
    status?.enrolled === true && status.replicaReady === false && isCoordinatorClient,
  );
  /** An enrolled device whose copy is ready can keep it as a vault of its own. */
  const recoverAvailable = $derived(status?.replicaReady === true && isCoordinatorClient);
  /** Whether the settings layout shows anything about this device's own copy, so an empty group takes no gap. */
  const settingsCopyContent = $derived(
    status?.enrolled === true && (firstCopyPending || recoverAvailable || (platform === "android" && !status.replicaReady)),
  );
  /** Failures that replace the content they block render in that place instead of the trailing error line. */
  const errorShownInPlace = $derived(
    error !== null
      && (!status
        || (!status.enrolled && platform === "desktop" && presentation === "onboarding" && !invitation)
        || (status.enrolled && presentation === "onboarding" && bootstrapReplicaOnEnroll && !status.replicaReady)),
  );

  function fail(cause: unknown): void {
    console.warn("sync device action failed", cause);
    error = formatSyncDeviceError(cause, t);
  }

  /** Marks `kind` as running and returns the request its end must name. */
  function startPanelAction(kind: DevicesPanelAction): number {
    const request = ++activityRequest;
    activity = transitionDevicesPanelActivity(activity, { type: "actionStarted", kind, request });
    return request;
  }

  function finishPanelAction(request: number): void {
    activity = transitionDevicesPanelActivity(activity, { type: "actionFinished", request });
  }

  /** Marks a pairing invitation as being created and returns the request its end must name. */
  function startPanelInvite(): number {
    const request = ++activityRequest;
    activity = transitionDevicesPanelActivity(activity, { type: "inviteStarted", request });
    return request;
  }

  function finishPanelInvite(request: number): void {
    activity = transitionDevicesPanelActivity(activity, { type: "inviteFinished", request });
  }

  function applyNetworkAccess(next: DesktopNetworkAccess): void {
    networkAccess = next;
    if (
      next.state === "authorizationRequired"
      || next.state === "manualActionRequired"
      || next.state === "networkConfirmationRequired"
    ) {
      networkStepsVisible = true;
    }
  }

  async function loadStatus(): Promise<PairingStatus> {
    const next = await readPairingStatus();
    status = next;
    if (next.networkAccess) applyNetworkAccess(next.networkAccess);
    if (presentation === "settings" && platform === "desktop") {
      if (next.pendingEnrollment) {
        addDialog ??= { source: "phone", forRequest: true };
      } else if (addDialog?.forRequest && !invitation && !inviting && !error) {
        // A dialog opened only for a request that ended without an answer has nothing left to show.
        addDialog = null;
      }
    }
    onStatusChange?.(next);
    return next;
  }

  /** Answers the waiting enrollment; a decline spends the invitation, so a fresh one replaces it. */
  async function respondToPendingEnrollment(approve: boolean): Promise<void> {
    const pending = status?.pendingEnrollment;
    if (!pending || busy !== null) return;
    const started = startPanelAction("approval");
    error = null;
    approvalError = null;
    notice = null;
    let answered = false;
    try {
      await respondToEnrollment(pending.requestId, approve);
      answered = true;
    } catch (cause) {
      approvalError = formatSyncDeviceError(cause, t);
    } finally {
      finishPanelAction(started);
    }
    if (answered && !approve) {
      invitation = null;
      await showInvitation();
    } else if (answered) {
      // Onboarding keeps the spent code on screen behind the join modal, which covers it until the user continues.
      if (presentation === "onboarding") approvedDevice = pending;
      else invitation = null;
      if (presentation === "settings") addDialog = null;
    }
    try {
      await loadStatus();
    } catch (cause) {
      fail(cause);
    }
    if (answered && approve && presentation === "onboarding") await settleApprovedEnrollment();
  }

  /** Gives an approved device time to finish enrolling before onboarding offers a new code. */
  async function settleApprovedEnrollment(): Promise<void> {
    for (let attempt = 0; attempt < APPROVED_ENROLLMENT_SETTLE_ATTEMPTS; attempt += 1) {
      if (status?.enrolled) return;
      await new Promise<void>((resolve) => window.setTimeout(resolve, APPROVED_ENROLLMENT_SETTLE_INTERVAL_MS));
      try {
        await loadStatus();
      } catch (cause) {
        fail(cause);
        return;
      }
    }
    approvedDevice = null;
    if (!status?.enrolled && busy === null) {
      invitation = null;
      await showInvitation();
    }
  }

  /** Closing the Connect dialog while a device waits declines it rather than leaving it to time out. */
  function closeAddDialog(): void {
    if (busy === "approval" || busy === "pair") return;
    if (status?.pendingEnrollment) {
      // A failed decline means the request already ended, which is the outcome closing asks for.
      void respondToEnrollment(status.pendingEnrollment.requestId, false)
        .catch(() => undefined)
        .finally(() => void loadStatus().catch(() => undefined));
    }
    addDialog = null;
    invitation = null;
    approvalError = null;
    codeError = null;
    if (serverAddOpen) {
      serverAddOpen = false;
      void loadServer();
    }
  }

  /** Shows the sync state a finished server add left, read before the held view is released. */
  async function releaseSyncView(): Promise<void> {
    try {
      await loadStatus();
    } catch (cause) {
      fail(cause);
    } finally {
      holdUnsynced = false;
    }
  }

  async function refreshStatus(): Promise<void> {
    if (statusRefreshing) return;
    statusRefreshing = true;
    const showLoadingState = status === null;
    const started = showLoadingState ? startPanelAction("status") : null;
    error = null;
    try {
      await loadStatus();
    } catch (cause) {
      fail(cause);
    } finally {
      statusRefreshing = false;
      if (started !== null) finishPanelAction(started);
    }
  }

  /** Gives up waiting for the approved device and shows a code it or another device can use. */
  function replaceJoinWithNewCode(): void {
    invited = invitationBaseline(status);
    approvedDevice = null;
    invitation = null;
    void showInvitation();
  }

  /** Replaces an expired code, unless a join already spent it and still counts from what that code recorded. */
  function renewInvitation(): void {
    if (joinStage === null) void showInvitation();
  }

  async function showInvitation(): Promise<void> {
    const started = startPanelInvite();
    error = null;
    notice = null;
    approvalError = null;
    try {
      const nextInvitation = await createPairingInvitation();
      // A new invitation cancels any request that used the previous one.
      if (status?.pendingEnrollment) status = { ...status, pendingEnrollment: null };
      invited = invitationBaseline(status);
      invitation = nextInvitation;
      if (invitation.networkAccess) applyNetworkAccess(invitation.networkAccess);
    } catch (cause) {
      fail(cause);
    } finally {
      finishPanelInvite(started);
    }
  }

  /**
   * Opens the Connect dialog on its first tab. When this computer can invite, a fresh pairing code is made for the
   * phone and computer tabs, whose steps start with allowing phone connections when the firewall still blocks them.
   */
  function openAddDialog(): void {
    const first = addSources[0];
    if (!first) return;
    addDialog = { source: first, forRequest: false };
    error = null;
    codeError = null;
    if (!status?.canInvite) return;
    if (desktopQrAvailable && !PairingQrCode) {
      qrViewLoading = true;
      void loadQrCode();
    }
    if (inviting) return;
    invitation = null;
    void showInvitation();
  }

  /** Reports a server change and lists the vault's server as it now is. */
  function serverChanged(message: string): void {
    notice = message;
    addDialog = null;
    serverAddOpen = false;
    void loadServer();
  }

  async function updateNetworkAccess(grant: boolean): Promise<void> {
    const started = startPanelAction("network");
    error = null;
    networkError = null;
    notice = null;
    try {
      applyNetworkAccess(
        grant
          ? await grantDesktopNetworkAccess()
          : await revokeDesktopNetworkAccess(),
      );
      notice = grant ? null : t("syncDevices.networkAccessRevoked");
    } catch (cause) {
      networkError = formatSyncDeviceError(cause, t);
    } finally {
      finishPanelAction(started);
    }
  }

  async function grantNetworkAccess(): Promise<void> {
    confirmation = null;
    await updateNetworkAccess(true);
  }

  async function revokeNetworkAccess(): Promise<void> {
    confirmation = null;
    await updateNetworkAccess(false);
  }

  /** Pauses sync after the user confirms it, and resumes it at once. */
  function requestPause(paused: boolean): void {
    if (paused) confirmation = { kind: "pause" };
    else void setPaused(false);
  }

  async function setPaused(paused: boolean): Promise<void> {
    confirmation = null;
    pauseError = null;
    pauseBusy = true;
    try {
      await sync.setPaused(paused);
    } catch (cause: unknown) {
      console.warn("sync pause change failed", cause);
      pauseError = t("sync.pauseFailed");
    } finally {
      pauseBusy = false;
    }
  }

  function setNetworkAccess(enabled: boolean): void {
    if (enabled) confirmation = { kind: "network" };
    else confirmation = { kind: "networkRevoke" };
  }

  /** Shows `next` below the onboarding title, focusing its code field unless the keyboard chose it from the tabs. */
  function chooseOnboardingSource(next: "phone" | ConnectSource, fromKeyboard: boolean): void {
    if (onboardingConnectBusy) return;
    onboardingSource = next;
    codeError = null;
    if (!fromKeyboard && next !== "phone") void onboardingSteps?.focusField();
  }

  /**
   * Joins the synced vault with `encoded`. A phone joining from Settings goes straight on to its first copy, since it
   * only syncs once it holds the synced vault; when its own vault holds data, the user confirms the replacement first.
   */
  function acceptInvitation(encoded: string): void {
    if (replacesPhoneVaultOnJoin()) {
      confirmation = { kind: "joinAndCopy", code: encoded };
      return;
    }
    void joinSyncedVault(encoded);
  }

  /** Whether joining from these Settings replaces a phone vault that already holds data. */
  function replacesPhoneVaultOnJoin(): boolean {
    return platform === "android" && presentation === "settings" && status?.untouchedStarterVault === false;
  }

  async function joinSyncedVault(encoded: string): Promise<void> {
    confirmation = null;
    const started = startPanelAction("pair");
    error = null;
    codeError = null;
    notice = null;
    let enrolled: PairingStatus | null = null;
    try {
      const deviceLabel = await readSuggestedDeviceName();
      enrollmentCode = await readEnrollmentCode(encoded);
      await enrollWithDesktop(encoded, deviceLabel);
      enrolled = await loadStatus();
      addDialog = null;
      codeError = null;
    } catch (cause) {
      codeError = formatPairingCodeError(cause, t);
    } finally {
      enrollmentCode = null;
      finishPanelAction(started);
    }
    if (!enrolled) return;
    if (needsSyncedVaultCopy(enrolled)) await copySyncedVault();
    else if (joinedFromSettingsWithoutCopy(enrolled)) await copyFirst();
  }

  /** Whether this phone just joined from Settings and still waits for its first copy of the vault. */
  function joinedFromSettingsWithoutCopy(current: PairingStatus): boolean {
    return platform === "android"
      && presentation === "settings"
      && current.enrolled
      && !current.replicaReady
      && current.coordinatorEndpoint !== null;
  }

  /** Whether this phone is enrolled during onboarding but still waits for its first copy of the vault. */
  function needsSyncedVaultCopy(current: PairingStatus): boolean {
    return platform === "android"
      && presentation === "onboarding"
      && bootstrapReplicaOnEnroll
      && current.enrolled
      && !current.replicaReady;
  }

  /**
   * Copies the synced vault onto this phone during onboarding. A failure shows in place of the loader with a retry, and a
   * copy that is already running is left to the status poll.
   */
  async function copySyncedVault(): Promise<void> {
    const started = startPanelAction("bootstrap");
    error = null;
    try {
      const outcome = await requestVaultBootstrap();
      if (!outcome.inProgress) await loadStatus();
    } catch (cause) {
      fail(cause);
    } finally {
      finishPanelAction(started);
    }
  }

  /** Copies the synced vault to this device for the first time. */
  async function copyFirst(): Promise<void> {
    confirmation = null;
    const started = startPanelAction("bootstrap");
    error = null;
    notice = null;
    try {
      const outcome = await requestVaultBootstrap();
      if (outcome.inProgress) {
        notice = t("syncDevices.copyInProgress");
        return;
      }
      await loadStatus();
      notice = t("syncDevices.copied");
      if (outcome.activated) onActivated?.();
    } catch (cause) {
      fail(cause);
    } finally {
      finishPanelAction(started);
    }
  }

  async function removeDevice(deviceId: string): Promise<void> {
    confirmation = null;
    const started = startPanelAction("remove");
    error = null;
    try {
      await removeEnrolledDevice(deviceId);
      await loadStatus();
      invitation = null;
      notice = t("syncDevices.removed");
    } catch (cause) {
      fail(cause);
    } finally {
      finishPanelAction(started);
    }
  }

  async function recover(): Promise<void> {
    confirmation = null;
    const started = startPanelAction("recover");
    error = null;
    try {
      await recoverLocalVaultCopy();
      await loadStatus();
      notice = t("syncDevices.recovered");
      onActivated?.();
    } catch (cause) {
      fail(cause);
    } finally {
      finishPanelAction(started);
    }
  }

  /** Resets sync on a device that lost its sync network key, so its next start may create a new identity. */
  async function resetLostIdentity(): Promise<void> {
    confirmation = null;
    const started = startPanelAction("reset");
    error = null;
    try {
      await resetSyncState();
      await loadStatus();
      notice = t("syncDevices.identityResetDone");
    } catch (cause) {
      console.warn("sync reset failed", cause);
      error = t("syncDevices.identityResetFailed");
    } finally {
      finishPanelAction(started);
    }
  }

  async function cancelReceive(): Promise<void> {
    try {
      await cancelDesktopBundleReceive();
    } catch (cause) {
      fail(cause);
    }
  }

  /** Starts the first copy after confirmation, or cancels the copy that is running. */
  function handleFirstCopyAction(): void {
    if (busy === "bootstrap") {
      void cancelReceive();
      return;
    }
    confirmation = { kind: "firstCopy" };
  }

  /** Lets the user choose an empty folder for the first copy of the synced vault on this computer. */
  async function chooseJoinFolder(): Promise<void> {
    const started = startPanelAction("joinFolder");
    error = null;
    try {
      const chosen = await pickJoinFolder();
      if (chosen !== null) joinFolder = chosen;
    } catch (cause) {
      fail(cause);
    } finally {
      finishPanelAction(started);
    }
  }

  async function useDefaultJoinFolder(): Promise<void> {
    const started = startPanelAction("joinFolder");
    error = null;
    try {
      await resetJoinFolder();
      joinFolder = null;
    } catch (cause) {
      fail(cause);
    } finally {
      finishPanelAction(started);
    }
  }

  /** Copies the synced vault here again after sync reported that this copy can no longer catch up. */
  async function getFreshCopy(): Promise<void> {
    const outcome = await requestVaultBootstrap();
    if (outcome.inProgress) throw new Error("finish or retry the current vault transfer first");
    await loadStatus();
    if (outcome.activated) onActivated?.();
  }

  /** Reads the vault's server for the sync control; without it the control lists devices only. */
  async function loadServer(): Promise<void> {
    try {
      server = await getSyncServerStatus();
    } catch (cause: unknown) {
      console.warn("sync server status could not be loaded", cause);
    }
  }

  async function loadQrCode(): Promise<void> {
    try {
      PairingQrCode = (await import("./PairingQrCode.svelte")).default;
    } catch (cause: unknown) {
      console.warn("the pairing QR code view could not be loaded", cause);
    } finally {
      qrViewLoading = false;
    }
  }

  onMount(() => {
    if (presentation === "control" && systemDeviceName === null) {
      readSuggestedDeviceName()
        .then((name) => { systemDeviceName = name; })
        .catch((error: unknown) => console.warn("Failed to read the system device name:", error));
    }
    if (presentation !== "onboarding") void loadServer();
    if (presentation === "onboarding" && platform === "desktop" && desktopQrAvailable) void loadQrCode();
    const prepareOnboarding = (): void => {
      if (status && needsSyncedVaultCopy(status) && busy === null) {
        void copySyncedVault();
        return;
      }
      if (presentation !== "onboarding" || status?.enrolled || platform !== "desktop") return;
      if (!invitation) void showInvitation();
    };
    if (status) {
      onStatusChange?.(status);
      prepareOnboarding();
      void refreshStatus();
    } else {
      void refreshStatus().then(prepareOnboarding);
    }
    const timer = window.setInterval(() => {
      if (busy || statusRefreshing) return;
      const invitationCode = invitation?.invitation;
      void loadStatus().then((next) => {
        if (
          invitationCode
          && invitation?.invitation === invitationCode
          && invited
          && hasNewEnrolledDevice(invited.deviceIds, next.devices)
        ) {
          if (presentation !== "onboarding") invitation = null;
          if (presentation === "settings") addDialog = null;
        }
      }).catch(() => undefined);
    }, 3_000);
    return () => window.clearInterval(timer);
  });
</script>

{#snippet deviceIdentity(kind: OtherDeviceKind, name: string, detail: string, unreachableSince: number | null = null)}
  <div class="flex items-center gap-2.5">
    <DeviceAvatar {kind} label={name} />
    <span class="min-w-0 flex-1">
      <span class="flex min-w-0 items-center gap-1.5">
        <span class="truncate font-medium text-foreground">{name}</span>
        {#if unreachableSince !== null}
          {@const unreachable = t("syncDevices.unreachableSince", syncShortTimestamp(unreachableSince))}
          <span class="inline-flex shrink-0 text-muted-foreground" role="img" aria-label={unreachable} data-app-tooltip={unreachable}>
            <RefreshCwOff size={13} strokeWidth={1.8} aria-hidden="true" />
          </span>
        {/if}
      </span>
      {#if detail}<span class="block truncate text-panel-detail text-muted-foreground">{detail}</span>{/if}
    </span>
  </div>
{/snippet}

{#snippet onboardingLoader()}
  <div
    class="grid min-h-56 place-items-center"
    role="status"
    aria-label={t("common.loading")}
  >
    <LoaderCircle size={24} strokeWidth={1.8} class="animate-spin text-muted-foreground" />
  </div>
{/snippet}

{#snippet invitePanel(current: PairingStatus, device: "phone" | "computer")}
  {#if desktopQrAvailable && current.pendingEnrollment}
    <EnrollmentApproval
      pending={current.pendingEnrollment}
      busy={busy === "approval"}
      error={approvalError}
      onRespond={(approve) => void respondToPendingEnrollment(approve)}
    />
  {/if}
  {#if desktopQrAvailable && invitation && !qrViewLoading}
    <!-- The same numbered steps as the other sources, with the firewall step first when this computer needs it. -->
    <div class="mx-auto flex w-full max-w-md min-w-0 flex-col items-center gap-4">
      {#if invitation}
        {@const offset = networkStepsVisible ? 1 : 0}
        {@const total = 3 + offset}
        <ol class="flex w-full flex-col">
          {#if networkStepsVisible}
            <NumberedStep number={1} {total}>
              <div class="flex min-w-0 flex-1 flex-col items-start gap-2 pt-0.5 pb-4">
                <p class="text-sm leading-5 text-foreground">{t("syncDevices.networkAccessDescription")}</p>
                {#if networkAccess?.state === "authorizationRequired" || networkAccess?.state === "networkConfirmationRequired"}
                  <button
                    type="button"
                    class={`${buttonClass} bg-background`}
                    disabled={busy !== null}
                    onclick={() => { confirmation = { kind: "network" }; }}
                  >
                    {#if busy === "network"}<LoaderCircle size={14} strokeWidth={2.1} class="shrink-0 animate-spin" aria-hidden="true" />{:else}<Network size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />{/if}
                    {t("syncDevices.allowNetworkAccess")}
                  </button>
                {:else if networkAccess?.state === "granted" || networkAccess?.state === "notRequired"}
                  <p class="text-[0.8rem] leading-5 text-muted-foreground">{t("syncDevices.networkAccessGranted")}</p>
                {:else if networkAccess?.state === "manualActionRequired"}
                  <Notice class="text-[0.8rem] leading-5" tone="warning" copy={false} message={t("syncDevices.networkAccessManual")} />
                {/if}
                {#if networkError}
                  <Notice class="text-[0.8rem] leading-5" message={networkError} />
                {/if}
              </div>
            </NumberedStep>
          {/if}
          <NumberedStep number={1 + offset} {total}>
            <p class="min-w-0 pt-0.5 pb-4 text-sm leading-5 text-foreground">
              {device === "phone" ? t("syncDevices.phoneSteps.install") : t("syncDevices.computerSteps.installOther")}
            </p>
          </NumberedStep>
          <NumberedStep number={2 + offset} {total}>
            <p class="min-w-0 pt-0.5 pb-4 text-sm leading-5 text-foreground">
              {#if device === "phone"}
                {t("syncDevices.computerSteps.goTo")}
                <SettingsPath trail={[t("settings.section.data"), t("sync.heading")]} />
              {:else}
                {t("syncDevices.computerSteps.goToThere")}
                <SettingsPath trail={[t("settings.section.data"), t("sync.heading"), t("syncDevices.addDevice")]} />
              {/if}
            </p>
          </NumberedStep>
          <NumberedStep number={3 + offset} {total}>
            {#if device === "computer"}
              <!-- A computer has no camera to rely on, so it gets the text code alone. -->
              <div class="min-w-0 flex-1 pt-0.5">
                <p class="text-sm leading-5 text-foreground">{t("syncDevices.computerSteps.enterThisCode")}</p>
                {#if PairingQrCode}
                  <div class={cn("mt-4", stepCenteredBlockClass)}>
                    <div class="w-full max-w-72">
                      <PairingQrCode {invitation} view="code" onExpired={renewInvitation} />
                    </div>
                  </div>
                {/if}
              </div>
            {:else}
            <div class="min-w-0 flex-1 pt-0.5">
              <!-- The phone scans the QR code or pastes the text code, so the step names both as tabs, as the phone's own last step does. -->
              <p class="text-sm leading-5 text-foreground">
                <ConnectSourceTabs
                  sources={[
                    { id: "qr", label: t("syncDevices.codeMode.scan") },
                    { id: "code", label: t("syncDevices.codeMode.paste") },
                  ]}
                  active={phoneCodeView}
                  idPrefix="phone-code-mode"
                  panelId="phone-code-view"
                  onChoose={(view) => { phoneCodeView = view; }}
                />
                {t("syncDevices.codeMode.pairingCode")}
              </p>
              {#if PairingQrCode}
                <div
                  id="phone-code-view"
                  role="tabpanel"
                  aria-labelledby={`phone-code-mode-${phoneCodeView}`}
                  class={cn("mt-4", stepCenteredBlockClass)}
                >
                  {#if welcomeScreen}
                    <!-- The welcome screen fits without scrolling, so the QR code takes what room is left, down to a size phones still scan. -->
                    <div class="w-full max-w-96" {@attach fitWidthToScroller(QR_FIT_BOUNDS)}>
                      <PairingQrCode {invitation} view={phoneCodeView} onExpired={renewInvitation} />
                    </div>
                  {:else}
                    <div class="w-full max-w-72">
                      <PairingQrCode {invitation} view={phoneCodeView} onExpired={renewInvitation} />
                    </div>
                  {/if}
                </div>
              {/if}
            </div>
            {/if}
          </NumberedStep>
        </ol>
      {/if}
      {#if approvalError && !current.pendingEnrollment}
        <Notice class="w-full max-w-88 justify-center text-[0.8rem] leading-5" message={approvalError} />
      {/if}
    </div>
  {:else if error}
    <div class="flex min-h-56">
      <Notice
        layout="fill"
        class="text-sm"
        message={error}
        retryLabel={t("syncDevices.retry")}
        onRetry={() => (busy !== null ? undefined : showInvitation())}
      />
    </div>
  {:else}
    {@render onboardingLoader()}
  {/if}
{/snippet}

{#snippet serverControls(variant: "row" | "device" | "inline")}
  <SyncServer
    buttonClass={platform === "android" ? `${buttonClass} min-h-12` : buttonClass}
    {variant}
    canManage={!syncing || canManageServer}
    onAddStarted={() => { holdUnsynced = !syncing; }}
    onAddEnded={releaseSyncView}
    onChanged={serverChanged}
  />
{/snippet}

{#snippet addInvite(device: "phone" | "computer")}
  {#if status}{@render invitePanel(status, device)}{/if}
{/snippet}

<section class={presentation === "control" ? "" : "flex flex-col gap-4"}>
  {#snippet connectSourceTabs()}
    <ConnectSourceTabs
      sources={onboardingSources}
      active={onboardingSource}
      disabled={onboardingConnectBusy || joinStage !== null}
      idPrefix="onboarding-connect-tab"
      panelId="onboarding-connect-panel"
      onChoose={chooseOnboardingSource}
    />
  {/snippet}
  {#if presentation === "onboarding"}
    <!-- A phone title is narrower and balanced, so it wraps into two even lines instead of one line twice as wide as the panel
         below it; a desktop title starts as high as every welcome screen title and keeps its size. -->
    <h1 class={welcomeScreen
      ? "mx-auto mb-3 max-w-3xl text-center text-2xl leading-tight font-semibold tracking-tight text-balance text-foreground @min-[560px]:text-3xl @min-[860px]:text-4xl"
      : "mx-auto mb-2 max-w-2xl text-center text-2xl leading-snug font-semibold text-balance text-foreground min-[560px]:text-3xl"}>
      {#if platform === "android"}
        <!-- The phone title ends its first line on the possessive, so both sources share the second line. -->
        <span class="block">{t("syncDevices.connectTitleYour")}</span>
      {:else}
        {t("syncDevices.connectTitle")}
      {/if}
      {@render connectSourceTabs()}
    </h1>
  {/if}
  {#if presentation === "settings"}
    <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("sync.heading")}</h2>
  {/if}

  {#if busy === "status"}
    {#if presentation === "onboarding"}
      {@render onboardingLoader()}
    {:else}
      <Loading layout="fill" label={t("settings.data.loadingFolder")} />
    {/if}
  {:else if status}
    {#if presentation === "settings" && syncing && sync.status.state !== "off"}
      <SwitchField
        label={t("sync.pause")}
        description={t("sync.pauseDescription")}
        checked={sync.status.paused}
        disabled={pauseBusy}
        onChange={requestPause}
      />
      {#if pauseError}
        <Notice class="px-1 text-[0.8rem] leading-5" message={pauseError} />
      {/if}
    {/if}
    {#if presentation === "settings" && desktopNetworkAccessSetting}
      <SwitchField
        label={t("syncDevices.networkAccessHeading")}
        description={networkAccessDescription}
        checked={networkAccessEnabled}
        disabled={controlsBusy || networkAccess?.state === "notRequired" || networkAccess?.state === "manualActionRequired"}
        onChange={setNetworkAccess}
      />
      {#if networkError}
        <Notice class="px-1 text-[0.8rem] leading-5" message={networkError} />
      {/if}
    {/if}
    <fieldset
      disabled={halted}
      aria-disabled={halted}
      class={halted ? "m-0 flex min-w-0 flex-col gap-4 border-0 p-0 opacity-50 transition-opacity" : "contents"}
    >
    {#if presentation === "settings" && (authorityContext || platform === "desktop" || syncing)}
      <div class="flex min-w-0 flex-col gap-2">
      <SettingsActionRow label={t("syncDevices.syncedDevices")} description={t("syncDevices.syncedDevicesDescription")}>
        {#snippet actions()}
          {#if platform === "desktop" && addSources.length > 0}
            <button type="button" class={buttonClass} disabled={busy !== null && busy !== "invite"} onclick={openAddDialog}>
              <Plus size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
              {t("syncDevices.addDevice")}
            </button>
          {/if}
        {/snippet}
      </SettingsActionRow>
    {#if authorityContext}
      <SyncDevicesList
        {buttonClass}
        context={authorityContext}
        mobileLayout={platform === "android"}
        removableDeviceIds={status.devices.map((device) => device.deviceId)}
        removeDisabled={controlsBusy || pairingDisabled}
        onRemove={(deviceId) => { confirmation = { kind: "remove", deviceId }; }}
      >
        {#snippet serverDetails()}
          {#if serverListed}{@render serverControls("inline")}{/if}
        {/snippet}
        {#if !serverListed}{@render serverControls("device")}{/if}
      </SyncDevicesList>
    {:else}
      {@render serverControls("device")}
    {/if}
      </div>
    {/if}
    {#if platform === "android" && presentation === "settings" && syncing && server === null && canManageServer}
      {@render serverControls("row")}
    {/if}
    <fieldset
      disabled={pairingDisabled}
      class={presentation === "settings" && settingsCopyContent
        ? `m-0 flex min-w-0 flex-col gap-3 border-0 p-0 ${pairingDisabled ? "opacity-50" : ""}`
        : "contents"}
    >
    {#if presentation === "onboarding" && status.enrolled}
      <!-- The join modal below covers the add device screen, which stays as it was. -->
    {:else}
      {#if presentation === "control"}
        <div class="flex flex-col gap-2 px-2 py-1.5">
          <h3 class="text-panel-detail font-semibold text-muted-foreground">{t("syncDevices.heading")}</h3>
          {#each controlDevices as device (device.id)}
            {@render deviceIdentity(device.kind, device.name, device.detail, device.unreachableSince)}
          {/each}
        </div>
        {#if warnings.length > 0}
        <div class="flex flex-col gap-2 px-2 py-1.5">
          <h3 class="text-panel-detail font-semibold text-muted-foreground">{t("sync.warnings.heading")}</h3>
          {#each warnings as warning (warning.key)}
            <div class="flex items-start gap-2.5">
              <!-- The avatar centers on a title line and one detail line, like a device row, however far the detail wraps. -->
              <span class="grid shrink-0 place-items-center">
                <span class="invisible col-start-1 row-start-1 w-0" aria-hidden="true">
                  <span class="block font-medium">&nbsp;</span>
                  <span class="block text-panel-detail">&nbsp;</span>
                </span>
                <span class="col-start-1 row-start-1 flex"><SyncWarningAvatar label={warning.title} /></span>
              </span>
              <span class="min-w-0 flex-1">
                <span class="block font-medium text-foreground">{warning.title}</span>
                <span class="block text-panel-detail text-muted-foreground">{warning.detail}</span>
              </span>
            </div>
          {/each}
        </div>
      {/if}
      {:else if shownDevices.length > 0 && presentation !== "onboarding"}
        {#each shownDevices as device (device.deviceId)}
          {@const name = enrolledDeviceName(device)}
          <SettingsActionRow label={name} description={enrolledDeviceDetail(device)}>
            {#snippet icon()}
              <DeviceAvatar kind={enrolledDeviceAvatarKind(device)} label={name} size={SETTINGS_ROW_AVATAR_SIZE} />
            {/snippet}
            {#snippet actions()}
              <button
                type="button"
                class={buttonClass}
                disabled={controlsBusy}
                onclick={() => { confirmation = { kind: "remove", deviceId: device.deviceId }; }}
              >
                <CircleMinus size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
                {t("syncDevices.remove")}
              </button>
            {/snippet}
          </SettingsActionRow>
        {/each}
      {:else if presentation !== "onboarding" && !authorityContext && platform === "android"}
        <p class="px-1 py-1 text-[0.866667rem] text-muted-foreground">{t("syncDevices.noDevices")}</p>
      {/if}
    {/if}

    {#if platform === "desktop" && presentation === "onboarding"}
      <ConnectSteps
        bind:this={onboardingSteps}
        bind:serverBusy={onboardingServerBusy}
        source={onboardingSource === "phone" ? null : onboardingSource}
        busy={busy === "pair" || joinStage !== null}
        {enrollmentCode}
        error={codeError}
        startOnEmptyServer
        panelId="onboarding-connect-panel"
        labelledBy={`onboarding-connect-tab-${onboardingSource}`}
        onSubmit={(code) => acceptInvitation(code)}
        onEdit={() => { codeError = null; }}
        onServerActivated={() => onActivated?.()}
      >
        {@render invitePanel(status, "phone")}
      </ConnectSteps>
    {:else if (!status.enrolled || joinStage !== null) && platform === "android" && presentation !== "control"}
      <!-- A phone joins only through a computer or a server, so it has no QR code of its own to show. -->
      {#if presentation === "settings"}
        <p class="px-1 text-[0.866667rem] leading-6 text-foreground">
          {t("syncDevices.connectTitleYour")}
          {@render connectSourceTabs()}
        </p>
      {/if}
      <ConnectSteps
        bind:this={onboardingSteps}
        bind:serverBusy={onboardingServerBusy}
        platform="android"
        autoScan={presentation === "onboarding"}
        source={onboardingSource === "phone" ? "computer" : onboardingSource}
        busy={busy === "pair" || joinStage !== null}
        {enrollmentCode}
        error={codeError}
        panelId="onboarding-connect-panel"
        labelledBy={`onboarding-connect-tab-${onboardingSource}`}
        onSubmit={acceptInvitation}
        onEdit={() => { codeError = null; }}
        onServerActivated={() => onActivated?.()}
      />
    {/if}

    {#if presentation === "control" || (status.enrolled && presentation !== "onboarding")}
      {#if presentation === "settings" && firstCopyPending}
        <p class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{t("syncDevices.copyHereDescription")}</p>
        {#if platform === "desktop"}
          <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 px-1">
            <div class="min-w-0 flex-1 text-[0.8rem] leading-5">
              <div class="text-foreground">{t("syncDevices.joinFolder")}</div>
              <div class="break-all text-muted-foreground">{joinFolder ?? t("syncDevices.joinFolderDefault")}</div>
            </div>
            <div class="flex shrink-0 gap-2">
              {#if joinFolder !== null}
                <button type="button" class={buttonClass} disabled={busy !== null} onclick={() => void useDefaultJoinFolder()}>
                  <RotateCcw size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
                  {t("syncDevices.useDefaultJoinFolder")}
                </button>
              {/if}
              <button type="button" class={buttonClass} disabled={busy !== null} onclick={() => void chooseJoinFolder()}>
                <FolderOpen size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
                {t("syncDevices.chooseJoinFolder")}
              </button>
            </div>
          </div>
        {/if}
      {/if}
      {#if firstCopyPending || (presentation === "settings" && recoverAvailable)}
      <div class={presentation === "control"
        ? "flex flex-col"
        : "flex flex-wrap gap-2"}>
        {#if firstCopyPending}
          {#if presentation === "control"}<div role="separator" class="menu-separator"></div>{/if}
          <button
            type="button"
            class={presentation === "control" ? controlButtonClass : primaryButtonClass}
            disabled={busy !== null && busy !== "bootstrap"}
            onclick={handleFirstCopyAction}
          >
            {#if presentation === "control"}
              <span class="min-w-0 truncate">{busy === "bootstrap" ? t("syncDevices.cancel") : t("syncDevices.copyHere")}</span>
              {#if busy === "bootstrap"}
                <LoaderCircle size={14} strokeWidth={1.8} class="shrink-0 animate-spin opacity-70" aria-hidden="true" />
              {:else}
                <ArrowRight size={14} strokeWidth={1.8} class="shrink-0 opacity-70" aria-hidden="true" />
              {/if}
            {:else}
              {#if busy === "bootstrap"}<LoaderCircle size={14} class="animate-spin" />{/if}
              {busy === "bootstrap" ? t("syncDevices.cancel") : t("syncDevices.copyHere")}
            {/if}
          </button>
        {/if}
        {#if presentation === "settings" && recoverAvailable}
          <button type="button" class={buttonClass} disabled={busy !== null} onclick={() => { confirmation = { kind: "recover" }; }}>
            <ArchiveRestore size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
            {t("syncDevices.recover")}
          </button>
        {/if}
      </div>
      {/if}
      {#if presentation === "settings"}
        {#if platform === "android" && !status.replicaReady}
          <p class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{t("syncDevices.localBackup")}</p>
        {/if}
      {/if}
    {/if}

    </fieldset>
    {#if presentation === "control" && onOpenDataSettings}
      <div role="separator" class="menu-separator"></div>
      <button
        type="button"
        class={controlButtonClass}
        disabled={syncNowRequest === "requesting" || !canRequestSync(sync.status)}
        onclick={() => void requestSyncNow()}
      >
        <span class={cn("min-w-0 truncate", syncNowRequest === "failed" && "text-destructive")}>
          {syncNowRequest === "failed" ? t("sync.syncNowFailed") : t("sync.syncNow")}
        </span>
        {#if syncNowRequest === "done"}
          <Check size={14} strokeWidth={1.9} class="shrink-0 opacity-70" aria-hidden="true" />
        {:else}
          <RefreshCw
            size={14}
            strokeWidth={1.8}
            class={cn("shrink-0 opacity-70", (syncNowRequest === "requesting" || sync.status.state === "syncing") && "animate-spin")}
            aria-hidden="true"
          />
        {/if}
      </button>
      <button type="button" class={controlButtonClass} onclick={onOpenDataSettings}>
        <span class="min-w-0 truncate">{t("syncDevices.syncSettings")}</span>
        <Settings size={14} strokeWidth={1.8} class="shrink-0 opacity-70" aria-hidden="true" />
      </button>
    {/if}
    {#if presentation === "settings" && status.identityLost}
      <div class="flex flex-col items-start gap-2 px-1">
        <Notice class="text-[0.8rem] leading-5" message={t("syncDevices.deviceKeyMissing")} />
        {#if !status.enrolled}
          <button type="button" class={buttonClass} disabled={busy !== null} onclick={() => { confirmation = { kind: "resetSync" }; }}>
            <RotateCcw size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
            {t("sync.reset.action")}
          </button>
        {/if}
      </div>
    {/if}
    </fieldset>
    {#if presentation === "settings"}
      {#if syncing}
        <SyncSection
          {buttonClass}
          {halted}
          mobileLayout={platform === "android"}
          bind:canManageServer
          onRecoverLocalCopy={recoverAvailable && busy === null ? () => { confirmation = { kind: "recover" }; } : undefined}
          onFreshCopy={isCoordinatorClient && status.replicaReady ? getFreshCopy : undefined}
        />
      {:else}
        <SyncRecoveryKitSetup {buttonClass} printable={platform === "desktop"} />
      {/if}
    {/if}
  {:else if error}
    {#if presentation === "onboarding"}
      <div class="flex min-h-56">
        <Notice
          layout="fill"
          class="text-sm"
          message={error}
          retryLabel={t("syncDevices.retry")}
          onRetry={() => (busy !== null ? undefined : refreshStatus())}
        />
      </div>
    {:else}
      <Notice
        class="px-1 text-[0.8rem] leading-5"
        message={error}
        retryLabel={t("syncDevices.retry")}
        onRetry={() => (busy !== null ? undefined : refreshStatus())}
      />
    {/if}
  {/if}

  {#if joinStage !== null}
    <DeviceJoinModal
      stage={joinStage}
      deviceKind={platform === "android" ? "computer" : approvedDevice?.deviceKind ?? "phone"}
      deviceLabel={joinDeviceLabel}
      onRetry={() => (busy !== null ? undefined : copySyncedVault())}
      onNewCode={replaceJoinWithNewCode}
      onContinue={() => onContinue?.()}
    />
  {/if}
  {#if presentation === "settings" && busy === "bootstrap"}
    <p role="status" class="flex items-center gap-2 px-1 text-[0.8rem] text-muted-foreground">
      <LoaderCircle size={14} strokeWidth={2} class="animate-spin" aria-hidden="true" />
      {t("syncDevices.workingCopy")}
    </p>
  {/if}
  {#if status?.revokedByCoordinator && presentation === "settings"}
    <p role="status" class="px-1 text-[0.8rem] leading-5 text-muted-foreground">
      {t("syncDevices.revokedByCoordinator")}
    </p>
  {/if}
  {#if notice && presentation !== "control" && presentation !== "onboarding"}<p role="status" class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{notice}</p>{/if}
  {#if error && !errorShownInPlace}<Notice class={`px-1 text-[0.8rem] leading-5 ${presentation === "onboarding" ? "justify-center" : ""}`} message={error} />{/if}
</section>

{#if desktopQrAvailable && platform === "desktop" && presentation === "settings" && addDialog && status}
  {#await import("./ConnectDialog.svelte") then module}
    {@const ConnectDialog = module.default}
    <ConnectDialog
      sources={addSources}
      initialSource={addDialog.source}
      invite={status.canInvite ? addInvite : undefined}
      addServer={{
        onStarted: () => { holdUnsynced = !syncing; serverAddOpen = true; },
        onEnded: releaseSyncView,
        onAdded: serverChanged,
      }}
      joinable={!status.enrolled}
      busy={busy === "pair"}
      {enrollmentCode}
      error={codeError}
      onSubmit={(code) => acceptInvitation(code)}
      onEdit={() => { codeError = null; }}
      onClose={closeAddDialog}
      onServerActivated={() => { addDialog = null; onActivated?.(); }}
    />
  {/await}
{/if}

{#if confirmation?.kind === "network"}
  <ConfirmDialog
    title={t("syncDevices.networkAccessConfirmTitle")}
    message={networkAccess?.state === "networkConfirmationRequired"
      ? t("syncDevices.networkAccessNetworkConfirmMessage")
      : t("syncDevices.networkAccessConfirmMessage")}
    confirmLabel={t("syncDevices.allowNetworkAccess")}
    cancelLabel={t("common.cancel")}
    danger={false}
    onConfirm={() => void grantNetworkAccess()}
    onCancel={() => { confirmation = null; }}
  />
{:else if confirmation?.kind === "networkRevoke"}
  <ConfirmDialog
    title={t("syncDevices.networkAccessRevokeTitle")}
    message={t("syncDevices.networkAccessRevokeMessage")}
    confirmLabel={t("syncDevices.networkAccessRevokeAction")}
    cancelLabel={t("common.cancel")}
    danger={false}
    onConfirm={() => void revokeNetworkAccess()}
    onCancel={() => { confirmation = null; }}
  />
{:else if confirmation?.kind === "remove"}
  {@const deviceId = confirmation.deviceId}
  <ConfirmDialog
    title={t("syncDevices.removeTitle")}
    message={t("syncDevices.removeMessage")}
    confirmLabel={t("syncDevices.remove")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void removeDevice(deviceId)}
    onCancel={() => { confirmation = null; }}
  />
{:else if confirmation?.kind === "recover"}
  <ConfirmDialog
    title={t("syncDevices.recoverTitle")}
    message={t("syncDevices.recoverMessage")}
    confirmLabel={t("syncDevices.recover")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void recover()}
    onCancel={() => { confirmation = null; }}
  />
{:else if confirmation?.kind === "resetSync"}
  <ConfirmDialog
    title={t("sync.reset.title")}
    message={t("syncDevices.identityResetMessage")}
    confirmLabel={t("sync.reset.action")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void resetLostIdentity()}
    onCancel={() => { confirmation = null; }}
  />
{:else if confirmation?.kind === "pause"}
  <ConfirmDialog
    title={t("sync.pauseConfirmTitle")}
    message={t("sync.pauseConfirmMessage")}
    confirmLabel={t("sync.pauseConfirmAction")}
    cancelLabel={t("common.cancel")}
    danger={false}
    onConfirm={() => void setPaused(true)}
    onCancel={() => { confirmation = null; }}
  />
{:else if confirmation?.kind === "firstCopy" || confirmation?.kind === "joinAndCopy"}
  {@const joinCode = confirmation.kind === "joinAndCopy" ? confirmation.code : null}
  <ConfirmDialog
    title={t("syncDevices.firstCopyTitle")}
    message={platform === "android"
      ? t("syncDevices.firstCopyAndroid")
      : t("syncDevices.firstCopyDesktop")}
    confirmLabel={t("syncDevices.firstCopyConfirm")}
    cancelLabel={t("common.cancel")}
    danger={false}
    onConfirm={() => void (joinCode === null ? copyFirst() : joinSyncedVault(joinCode))}
    onCancel={() => { confirmation = null; }}
  />
{/if}
