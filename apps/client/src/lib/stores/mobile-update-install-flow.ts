import type { MobileUpdateErrorCode, MobileUpdateEvent, MobileUpdateOutcome } from "$lib/api/mobile-updates";

/**
 * The lifecycle of one in-app APK update. Every in-flight phase carries the attempt's token and
 * target version, so a late event from an earlier attempt cannot move a newer one.
 */
export type MobileUpdateInstallState =
  | { readonly phase: "idle" }
  | { readonly phase: "preparing"; readonly token: number; readonly version: string }
  | { readonly phase: "permission"; readonly token: number; readonly version: string }
  | {
    readonly phase: "downloading";
    readonly token: number;
    readonly version: string;
    readonly receivedBytes: number;
    readonly totalBytes: number | null;
  }
  | { readonly phase: "verifying"; readonly token: number; readonly version: string }
  | { readonly phase: "installing"; readonly token: number; readonly version: string }
  | { readonly phase: "failed"; readonly version: string; readonly code: MobileUpdateErrorCode };

/** An input to the install lifecycle. */
export type MobileUpdateInstallEvent =
  | { readonly type: "start"; readonly token: number; readonly version: string }
  | { readonly type: "progress"; readonly token: number; readonly event: MobileUpdateEvent }
  | { readonly type: "finished"; readonly token: number; readonly outcome: MobileUpdateOutcome }
  | { readonly type: "failed"; readonly token: number; readonly code: MobileUpdateErrorCode }
  | { readonly type: "dismiss" };

type InFlightState = Extract<MobileUpdateInstallState, { readonly token: number }>;

/** The state before any attempt and after a finished or dismissed one. */
export const IDLE_MOBILE_UPDATE_INSTALL: MobileUpdateInstallState = { phase: "idle" };

/** Order of the in-flight phases; progress never moves an attempt backward. */
const PHASE_ORDER: Record<InFlightState["phase"], number> = {
  preparing: 0,
  permission: 1,
  downloading: 2,
  verifying: 3,
  installing: 4,
};

/**
 * Whether an attempt is running.
 *
 * @param state Current lifecycle state.
 */
export function isMobileUpdateInFlight(state: MobileUpdateInstallState): state is InFlightState {
  return "token" in state;
}

/**
 * The download progress as a fraction from 0 to 1, or null when it is unknown or not downloading.
 *
 * @param state Current lifecycle state.
 */
export function mobileUpdateDownloadFraction(state: MobileUpdateInstallState): number | null {
  if (state.phase !== "downloading" || state.totalBytes === null || state.totalBytes <= 0) return null;
  return Math.min(1, state.receivedBytes / state.totalBytes);
}

function progressState(current: InFlightState, event: MobileUpdateEvent): InFlightState {
  const { token, version } = current;
  const next: InFlightState = event.kind === "download"
    ? {
      phase: "downloading",
      token,
      version,
      receivedBytes: event.receivedBytes,
      totalBytes: event.totalBytes,
    }
    : { phase: event.kind, token, version };
  if (PHASE_ORDER[next.phase] < PHASE_ORDER[current.phase]) return current;
  if (next.phase === "downloading" && current.phase === "downloading" && next.receivedBytes < current.receivedBytes) {
    return current;
  }
  return next;
}

/**
 * Apply one event to the install lifecycle. Events for another attempt, and events that do not
 * fit the current phase, leave the state unchanged.
 *
 * @param state Current lifecycle state.
 * @param event What happened.
 * @returns The next state.
 */
export function transitionMobileUpdateInstall(
  state: MobileUpdateInstallState,
  event: MobileUpdateInstallEvent,
): MobileUpdateInstallState {
  switch (event.type) {
    case "start":
      if (isMobileUpdateInFlight(state)) return state;
      return { phase: "preparing", token: event.token, version: event.version };
    case "dismiss":
      return state.phase === "failed" ? IDLE_MOBILE_UPDATE_INSTALL : state;
    case "progress":
      if (!isMobileUpdateInFlight(state) || state.token !== event.token) return state;
      return progressState(state, event.event);
    case "finished":
      // A cancelled confirmation returns to the start; an install that returns lets the new
      // version take over at the next launch.
      if (!isMobileUpdateInFlight(state) || state.token !== event.token) return state;
      return IDLE_MOBILE_UPDATE_INSTALL;
    case "failed":
      if (!isMobileUpdateInFlight(state) || state.token !== event.token) return state;
      return { phase: "failed", version: state.version, code: event.code };
  }
}
