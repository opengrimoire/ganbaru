<script lang="ts">
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import CircleMinus from "@lucide/svelte/icons/circle-minus";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Keyboard from "@lucide/svelte/icons/keyboard";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Network from "@lucide/svelte/icons/network";
  import Plus from "@lucide/svelte/icons/plus";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Settings from "@lucide/svelte/icons/settings";
  import { onMount, untrack } from "svelte";
  import { getSyncServerStatus, resetSyncState, type SyncAuthorityDevice, type SyncServerView } from "$lib/api/sync";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { cn } from "$lib/utils";
  import {
    cancelDesktopBundleReceive,
    createPairingInvitation,
    getCachedPairingStatus,
    grantDesktopNetworkAccess,
    enrollWithDesktop,
    readEnrollmentCode,
    readSuggestedDeviceName,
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
  import { syncDeviceVersion } from "$lib/sync/status";
  import SyncServer from "$lib/components/sync/SyncServer.svelte";
  import SyncSection from "$lib/components/sync/SyncSection.svelte";
  import {
    formatSyncDeviceError,
    formatPairingCodeError,
    hasNewEnrolledDevice,
  } from "$lib/sync/add-device-workflow";
  import EnrollmentApproval from "./EnrollmentApproval.svelte";
  import DeviceAddedSuccess from "./DeviceAddedSuccess.svelte";
  import ConnectSourceTabs from "./ConnectSourceTabs.svelte";
  import NumberedStep, { stepCenteredBlockClass } from "$lib/components/ui/NumberedStep.svelte";
  import ConnectSteps, { type ConnectSource } from "./ConnectSteps.svelte";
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
  }: {
    platform: "desktop" | "android";
    presentation?: "settings" | "onboarding" | "control";
    initialInvitation?: PairingInvitation | null;
    initialStatus?: PairingStatus | null;
    bootstrapReplicaOnEnroll?: boolean;
    onActivated?: () => void;
    onStatusChange?: (status: PairingStatus) => void;
    onOpenDataSettings?: () => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const desktopQrAvailable = __GANBARU_BUILD_PLATFORM__ !== "android";
  /** The QR code view, loaded with the onboarding so the code arrives with its panel instead of after it. */
  let PairingQrCode = $state<typeof import("./PairingQrCode.svelte").default | null>(null);
  /** Whether the onboarding still waits for the QR code view, so the phone steps appear with their code. */
  let qrViewLoading = $state(untrack(() => presentation === "onboarding" && platform === "desktop" && desktopQrAvailable));
  let status = $state<PairingStatus | null>(
    untrack(() => initialStatus ?? getCachedPairingStatus() ?? null),
  );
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
  let deviceIdsAtInvitation = new Set(
    untrack(() => status?.devices.map((device) => device.deviceId) ?? []),
  );
  let codeDialogVisible = $state(false);
  /** Whether the phone steps show the pairing QR code or its text code to paste on the phone. */
  let phoneCodeView = $state<"qr" | "code">("qr");
  /**
   * Where this device gets a vault: on desktop a phone can scan this computer's code, while a phone
   * always joins another computer or a server, since two phones cannot pair directly.
   */
  let onboardingSource = $state<"phone" | ConnectSource>(untrack(() => platform === "android" ? "computer" : "phone"));
  let onboardingServerBusy = $state(false);
  let onboardingSteps = $state<{ focusField: () => Promise<void> } | null>(null);
  let qrDialogVisible = $state(false);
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
  const controlButtonClass = $derived(
    cn("menu-item min-w-0 justify-between gap-4 overflow-hidden", platform === "android" && "min-h-12"),
  );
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
  /** Whether this desktop must allow phone connections through the firewall before another device can join. */
  const networkAccessBlocksPairing = $derived(
    desktopNetworkAccessSetting
      && (networkAccess?.state === "authorizationRequired" || networkAccess?.state === "networkConfirmationRequired"),
  );
  /** Bumped to replay the flash on the Local network access setting, which re-creates the row. */
  let networkFlash = $state(0);
  const sync = getSync();
  const authorityState = getSyncAuthorityState();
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
    return build ? t("syncDevices.versionDetail", build.appVersion) : "";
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
  }

  /** Lists an enrolled device the way the authority list in Settings names it. */
  function authorityListedDevice(entry: SyncAuthorityDevice): ListedDevice {
    const version = syncDeviceVersion(sync.status, entry.device);
    return {
      id: entry.device.deviceId,
      kind: entry.kind === "server" ? "server" : entry.kind === "mobile" ? "phone" : "desktop",
      name: syncAuthorityDeviceName(t, entry),
      detail: version ? t("syncDevices.versionDetail", version) : "",
    };
  }

  /**
   * Every device of the vault for the title bar control, this one included, in the order Settings lists them:
   * computers, then phones, then servers. Before the enrolled devices load it falls back to the pairing status.
   */
  const controlDevices = $derived.by<ListedDevice[]>(() => {
    if (presentation !== "control" || !status) return [];
    const relay: ListedDevice[] = server?.mode === "relay"
      ? [{ id: "relay", kind: "relay", name: t("syncDevices.relayServer"), detail: serverDetail }]
      : [];
    if (authorityContext) {
      const live = authorityContext.authority.devices.filter((entry) => entry.removedRevision === null);
      const listed = syncSortedDevices(live, (entry) => syncAuthorityDeviceName(t, entry), localization.locale)
        .map(authorityListedDevice);
      const anchor: ListedDevice[] = server?.mode === "anchor" && !live.some((entry) => entry.kind === "server")
        ? [{ id: "anchor", kind: "server", name: t("syncDevices.anchorServer"), detail: serverDetail }]
        : [];
      return [...listed, ...anchor, ...relay];
    }
    const ownGiven = deviceNames()[status.deviceId];
    const ownVersion = sync.status.builds.thisDevice?.appVersion;
    const own: ListedDevice = {
      id: status.deviceId,
      kind: platform === "android" ? "phone" : "desktop",
      name: ownGiven ? t("sync.authority.ownDeviceName", ownGiven) : t("sync.authority.thisDevice"),
      detail: ownVersion ? t("syncDevices.versionDetail", ownVersion) : "",
    };
    const others = shownDevices
      .filter((device) => device.deviceId !== status?.deviceId)
      .map((device): ListedDevice => ({
        id: device.deviceId,
        kind: enrolledDeviceAvatarKind(device),
        name: enrolledDeviceName(device),
        detail: enrolledDeviceDetail(device),
      }));
    const ordered = [own, ...others].sort((left, right) => Number(left.kind === "phone") - Number(right.kind === "phone"));
    const anchor: ListedDevice[] = server?.mode === "anchor"
      ? [{ id: "anchor", kind: "server", name: t("syncDevices.anchorServer"), detail: serverDetail }]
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
  /** Whether the phone steps still show their loader instead of the steps or an error. */
  const phoneStepsLoading = $derived(
    !status?.pendingEnrollment && !(invitation && !qrViewLoading) && error === null,
  );
  /** Failures that replace the content they block render in that place instead of the trailing error line. */
  const errorShownInPlace = $derived(
    error !== null
      && (!status
        || (!status.enrolled && platform === "desktop" && presentation === "onboarding" && !invitation)
        || (status.enrolled && presentation === "onboarding" && bootstrapReplicaOnEnroll && !status.replicaReady)),
  );

  function fail(cause: unknown): void {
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
        qrDialogVisible = true;
      } else if (qrDialogVisible && !invitation && !inviting && !error) {
        // A dialog opened only for a request that ended without an answer has nothing left to show.
        qrDialogVisible = false;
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
      invitation = null;
      if (presentation === "settings") qrDialogVisible = false;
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
      if (status?.enrolled || (status && hasNewEnrolledDevice(deviceIdsAtInvitation, status.devices))) return;
      await new Promise<void>((resolve) => window.setTimeout(resolve, APPROVED_ENROLLMENT_SETTLE_INTERVAL_MS));
      try {
        await loadStatus();
      } catch (cause) {
        fail(cause);
        return;
      }
    }
    if (!status?.enrolled && !invitation && busy === null) await showInvitation();
  }

  /** Closing the dialog while a device waits declines it rather than leaving it to time out. */
  function closeInvitationDialog(): void {
    if (busy === "approval") return;
    if (status?.pendingEnrollment) {
      // A failed decline means the request already ended, which is the outcome closing asks for.
      void respondToEnrollment(status.pendingEnrollment.requestId, false)
        .catch(() => undefined)
        .finally(() => void loadStatus().catch(() => undefined));
    }
    qrDialogVisible = false;
    invitation = null;
    approvalError = null;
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

  async function showInvitation(): Promise<void> {
    const started = startPanelInvite();
    error = null;
    notice = null;
    approvalError = null;
    try {
      const nextInvitation = await createPairingInvitation();
      // A new invitation cancels any request that used the previous one.
      if (status?.pendingEnrollment) status = { ...status, pendingEnrollment: null };
      deviceIdsAtInvitation = new Set(status?.devices.map((device) => device.deviceId) ?? []);
      invitation = nextInvitation;
      if (invitation.networkAccess) applyNetworkAccess(invitation.networkAccess);
    } catch (cause) {
      fail(cause);
    } finally {
      finishPanelInvite(started);
    }
  }

  /**
   * Opens the pairing QR code, or flashes the Local network access setting when the firewall would keep the other
   * device out, since the code cannot work until that is allowed.
   */
  function openInvitationDialog(): void {
    if (networkAccessBlocksPairing) {
      networkFlash += 1;
      return;
    }
    qrDialogVisible = true;
    if (inviting) return;
    invitation = null;
    error = null;
    void showInvitation();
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

  async function acceptInvitation(encoded: string): Promise<void> {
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
      codeDialogVisible = false;
      codeError = null;
    } catch (cause) {
      codeError = formatPairingCodeError(cause, t);
    } finally {
      enrollmentCode = null;
      finishPanelAction(started);
    }
    if (enrolled && needsSyncedVaultCopy(enrolled)) await copySyncedVault();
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
    if (presentation === "control") void loadServer();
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
          && hasNewEnrolledDevice(deviceIdsAtInvitation, next.devices)
        ) {
          invitation = null;
        }
      }).catch(() => undefined);
    }, 3_000);
    return () => window.clearInterval(timer);
  });
</script>

{#snippet deviceIdentity(kind: OtherDeviceKind, name: string, detail: string)}
  <div class={cn("flex items-center gap-2.5", platform === "android" && "min-h-12")}>
    <DeviceAvatar {kind} label={name} />
    <span class="min-w-0 flex-1">
      <span class="block truncate font-medium text-foreground">{name}</span>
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

{#snippet phonePanel(current: PairingStatus)}
  {#if desktopQrAvailable && (current.pendingEnrollment || (invitation && !qrViewLoading))}
    <!-- The same numbered steps as the other sources, with the firewall step first when this computer needs it. -->
    <div class="mx-auto flex w-full max-w-md min-w-0 flex-col items-center gap-4">
      {#if current.pendingEnrollment}
        <EnrollmentApproval
          pending={current.pendingEnrollment}
          busy={busy === "approval"}
          onRespond={(approve) => void respondToPendingEnrollment(approve)}
        />
      {:else if invitation}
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
            <p class="min-w-0 pt-0.5 pb-4 text-sm leading-5 text-foreground">{t("syncDevices.phoneSteps.install")}</p>
          </NumberedStep>
          <NumberedStep number={2 + offset} {total}>
            <p class="min-w-0 pt-0.5 pb-4 text-sm leading-5 text-foreground">
              {t("syncDevices.computerSteps.goTo")}
              <SettingsPath trail={[t("settings.section.data"), t("syncDevices.heading")]} />
            </p>
          </NumberedStep>
          <NumberedStep number={3 + offset} {total}>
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
                  <div class="w-full max-w-72">
                    <PairingQrCode {invitation} view={phoneCodeView} onExpired={() => void showInvitation()} />
                  </div>
                </div>
              {/if}
            </div>
          </NumberedStep>
        </ol>
      {/if}
      {#if approvalError}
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

<section class={presentation === "control" ? "" : "flex flex-col gap-4"}>
  {#snippet connectSourceTabs()}
    <ConnectSourceTabs
      sources={onboardingSources}
      active={onboardingSource}
      disabled={onboardingConnectBusy}
      idPrefix="onboarding-connect-tab"
      panelId="onboarding-connect-panel"
      onChoose={chooseOnboardingSource}
    />
  {/snippet}
  {#if presentation === "onboarding" && status?.enrolled !== true}
    <!-- A narrower, balanced title wraps into two even lines instead of one line twice as wide as the panel below it. -->
    <h1 class="mx-auto mb-2 max-w-2xl text-center text-2xl leading-snug font-semibold text-balance text-foreground min-[560px]:text-3xl">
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
    <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("syncDevices.heading")}</h2>
    {#if desktopNetworkAccessSetting}
      {#key networkFlash}
        <div class={cn("rounded-md", networkFlash > 0 && "attention-flash")}>
          <SwitchField
            label={t("syncDevices.networkAccessHeading")}
            description={networkAccessDescription}
            checked={networkAccessEnabled}
            disabled={controlsBusy || networkAccess?.state === "notRequired" || networkAccess?.state === "manualActionRequired"}
            onChange={setNetworkAccess}
          />
        </div>
      {/key}
      {#if networkError}
        <Notice class="px-1 text-[0.8rem] leading-5" message={networkError} />
      {/if}
    {/if}
  {/if}

  {#if busy === "status"}
    {#if presentation === "onboarding"}
      {@render onboardingLoader()}
    {:else}
      <Loading layout="fill" label={t("settings.data.loadingFolder")} />
    {/if}
  {:else if status}
    {#if presentation === "settings" && authorityContext}
      <SyncDevicesList
        {buttonClass}
        context={authorityContext}
        mobileLayout={platform === "android"}
        removableDeviceIds={status.devices.map((device) => device.deviceId)}
        removeDisabled={controlsBusy || pairingDisabled}
        onRemove={(deviceId) => { confirmation = { kind: "remove", deviceId }; }}
      />
    {/if}
    <fieldset
      disabled={pairingDisabled}
      class={presentation === "settings"
        ? `m-0 flex min-w-0 flex-col gap-3 border-0 p-0 ${pairingDisabled ? "opacity-50" : ""}`
        : "contents"}
    >
    {#if presentation === "onboarding" && status.enrolled}
      {#if bootstrapReplicaOnEnroll && !status.replicaReady}
        {#if error && busy === null}
          <div class="flex min-h-56">
            <Notice
              layout="fill"
              class="text-sm"
              message={error}
              retryLabel={t("syncDevices.retry")}
              onRetry={() => (busy !== null ? undefined : copySyncedVault())}
            />
          </div>
        {:else}
          {@render onboardingLoader()}
        {/if}
      {:else}
        <DeviceAddedSuccess
          device={status.peerLabel ?? t(platform === "android" ? "syncDevices.desktopDevice" : "syncDevices.androidDevice")}
        />
      {/if}
    {:else}
      {#if presentation === "control"}
        <div class="flex flex-col gap-2 px-2 py-1.5">
          <h3 class="text-panel-detail font-semibold text-muted-foreground">{t("syncDevices.heading")}</h3>
          {#each controlDevices as device (device.id)}
            {@render deviceIdentity(device.kind, device.name, device.detail)}
          {/each}
          {#if controlDevices.length <= 1}
            <p class={cn("text-muted-foreground", platform === "android" && "flex min-h-12 items-center")}>{t("syncDevices.noDevices")}</p>
          {/if}
        </div>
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

    {#if platform === "desktop" && presentation === "settings" && status.canInvite}
      <SettingsActionRow
        label={status.enrolled ? t("syncDevices.addDevice") : t("syncDevices.createQr")}
        description={t("syncDevices.addDeviceDescription")}
      >
        {#snippet actions()}
          <button type="button" class={buttonClass} disabled={controlsBusy} onclick={openInvitationDialog}>
            <Plus size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
            {t("syncDevices.addDeviceAction")}
          </button>
        {/snippet}
      </SettingsActionRow>
      {#if !status.enrolled}
        <SettingsActionRow label={t("syncDevices.enterCode")} description={t("syncDevices.enterCodeDescription")}>
          {#snippet actions()}
            <button type="button" class={buttonClass} disabled={busy !== null} onclick={() => { codeDialogVisible = true; error = null; codeError = null; }}>
              <Keyboard size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
              {t("syncDevices.enterCodeAction")}
            </button>
          {/snippet}
        </SettingsActionRow>
      {/if}
    {:else if !status.enrolled && platform === "desktop" && presentation === "onboarding"}
      <ConnectSteps
        bind:this={onboardingSteps}
        bind:serverBusy={onboardingServerBusy}
        source={onboardingSource === "phone" ? null : onboardingSource}
        busy={busy === "pair"}
        {enrollmentCode}
        error={codeError}
        loading={onboardingSource === "phone" && phoneStepsLoading}
        startOnEmptyServer
        panelId="onboarding-connect-panel"
        labelledBy={`onboarding-connect-tab-${onboardingSource}`}
        onSubmit={(code) => void acceptInvitation(code)}
        onEdit={() => { codeError = null; }}
        onServerActivated={() => onActivated?.()}
      >
        {@render phonePanel(status)}
      </ConnectSteps>
    {:else if !status.enrolled && platform === "android" && presentation !== "control"}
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
        busy={busy === "pair"}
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
    {#if presentation === "settings"}
      <div class="my-3 h-px shrink-0 bg-border/50" aria-hidden="true"></div>
      <h3 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("sync.heading")}</h3>
      {#if syncing}
        <SyncSection
          {buttonClass}
          mobileLayout={platform === "android"}
          bind:canManageServer
          onRecoverLocalCopy={recoverAvailable && busy === null ? () => { confirmation = { kind: "recover" }; } : undefined}
          onFreshCopy={isCoordinatorClient && status.replicaReady ? getFreshCopy : undefined}
        />
      {:else}
        <SyncRecoveryKitSetup {buttonClass} printable={platform === "desktop"} />
      {/if}
      {#if syncing || platform === "desktop"}
        <SyncServer
          buttonClass={platform === "android" ? `${buttonClass} min-h-12` : buttonClass}
          canManage={!syncing || canManageServer}
          onAddStarted={() => { holdUnsynced = !syncing; }}
          onAddEnded={releaseSyncView}
        />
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

  {#if presentation !== "control" && busy === "bootstrap"}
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

{#if desktopQrAvailable && platform === "desktop" && qrDialogVisible && presentation === "settings"}
  {#await import("./PairingQrDialog.svelte")}
    <!-- Show the dialog frame immediately while the desktop-only QR dialog module loads. -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="fixed inset-0 z-90 flex items-center justify-center p-4" onclick={() => { qrDialogVisible = false; }}>
      <div class="surface-backdrop absolute inset-0"></div>
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div
        class="relative z-10 flex max-h-full w-full max-w-md flex-col overflow-y-auto surface-dialog px-5 py-5 sm:px-8"
        role="dialog"
        aria-modal="true"
        aria-labelledby="pairing-qr-loading-title"
        tabindex="-1"
        onclick={(event) => event.stopPropagation()}
      >
        <div>
          <div class="flex items-center justify-between gap-3">
            <h2 id="pairing-qr-loading-title" class="min-w-0 text-base font-semibold text-foreground">
              {t("syncDevices.qrDialogTitle")}
            </h2>
            <button
              type="button"
              class="flex size-8 shrink-0 items-center justify-center rounded-md text-xl leading-none text-muted-foreground hover:bg-accent hover:text-foreground"
              aria-label={t("common.close")}
              onclick={() => { qrDialogVisible = false; }}
            >
              &times;
            </button>
          </div>
          <p class="mt-1 text-[0.866667rem] leading-5 text-muted-foreground">
            {t("syncDevices.qrInstructions")}
          </p>
        </div>
        <div class="mt-5 grid justify-items-center gap-3" role="status" aria-label={t("common.loading")}>
          <div class="grid aspect-square w-full max-w-80 place-items-center bg-white">
            <LoaderCircle size={28} strokeWidth={1.8} class="animate-spin text-black/45" aria-hidden="true" />
          </div>
          <div class="h-5" aria-hidden="true"></div>
        </div>
        <div class="mx-auto mt-3 min-h-9"></div>
      </div>
    </div>
  {:then module}
    {@const PairingQrDialog = module.default}
    <PairingQrDialog
      {invitation}
      invitationError={inviting ? null : error}
      pendingEnrollment={status?.pendingEnrollment ?? null}
      approvalBusy={busy === "approval"}
      {approvalError}
      onRefresh={() => void showInvitation()}
      onRetry={() => showInvitation()}
      onRespondEnrollment={(approve) => void respondToPendingEnrollment(approve)}
      onClose={closeInvitationDialog}
    />
  {/await}
{/if}

{#if desktopQrAvailable && platform === "desktop" && codeDialogVisible}
  {#await import("./ConnectDialog.svelte") then module}
    {@const ConnectDialog = module.default}
    <ConnectDialog
      busy={busy === "pair"}
      {enrollmentCode}
      error={codeError}
      onSubmit={(code) => void acceptInvitation(code)}
      onEdit={() => { codeError = null; }}
      onClose={() => { if (busy !== "pair") { codeDialogVisible = false; codeError = null; } }}
      onServerActivated={() => { codeDialogVisible = false; onActivated?.(); }}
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
{:else if confirmation?.kind === "firstCopy"}
  <ConfirmDialog
    title={t("syncDevices.firstCopyTitle")}
    message={platform === "android"
      ? t("syncDevices.firstCopyAndroid")
      : t("syncDevices.firstCopyDesktop")}
    confirmLabel={t("syncDevices.firstCopyConfirm")}
    cancelLabel={t("common.cancel")}
    danger={false}
    onConfirm={() => void copyFirst()}
    onCancel={() => { confirmation = null; }}
  />
{/if}
