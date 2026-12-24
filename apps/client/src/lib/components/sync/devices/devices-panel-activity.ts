/** A sync devices action that holds the panel's controls while it runs. */
export type DevicesPanelAction = "status" | "network" | "pair" | "approval" | "bootstrap" | "remove" | "recover" | "reset" | "joinFolder";

/** What the panel reports as running: one action, or the pairing invitation being created. */
export type DevicesPanelBusy = DevicesPanelAction | "invite";

/**
 * The work in flight in the sync devices panel. Creating a pairing invitation is its own axis because Settings
 * keeps the other controls usable while it runs, so an action may start beside it. Each running variant carries
 * the request that started it, so only that request's end clears it.
 */
export interface DevicesPanelActivity {
  invite: { phase: "idle" } | { phase: "creating"; request: number };
  action: { phase: "idle" } | { phase: "running"; kind: DevicesPanelAction; request: number };
}

export type DevicesPanelActivityEvent =
  /** Creating the invitation numbered `request` started; it replaces any creation still running. */
  | { type: "inviteStarted"; request: number }
  /** The invitation creation numbered `request` ended, whether it succeeded or failed. */
  | { type: "inviteFinished"; request: number }
  /** The action numbered `request` started; it replaces any action still running. */
  | { type: "actionStarted"; kind: DevicesPanelAction; request: number }
  /** The action numbered `request` ended, whether it succeeded or failed. */
  | { type: "actionFinished"; request: number };

export const IDLE_DEVICES_PANEL_ACTIVITY: DevicesPanelActivity = { invite: { phase: "idle" }, action: { phase: "idle" } };

/**
 * The activity before the panel mounts: without a cached status it shows the status loading state until the first
 * status read, numbered above zero, replaces this placeholder.
 */
export function initialDevicesPanelActivity(statusCached: boolean): DevicesPanelActivity {
  if (statusCached) return IDLE_DEVICES_PANEL_ACTIVITY;
  return { invite: { phase: "idle" }, action: { phase: "running", kind: "status", request: 0 } };
}

/**
 * Apply one activity event. The end of a request that is no longer running returns the same state object, so
 * callers can tell an ignored move by identity.
 */
export function transitionDevicesPanelActivity(state: DevicesPanelActivity, event: DevicesPanelActivityEvent): DevicesPanelActivity {
  switch (event.type) {
    case "inviteStarted":
      return { ...state, invite: { phase: "creating", request: event.request } };
    case "inviteFinished":
      if (state.invite.phase !== "creating" || state.invite.request !== event.request) return state;
      return { ...state, invite: { phase: "idle" } };
    case "actionStarted":
      return { ...state, action: { phase: "running", kind: event.kind, request: event.request } };
    case "actionFinished":
      if (state.action.phase !== "running" || state.action.request !== event.request) return state;
      return { ...state, action: { phase: "idle" } };
  }
}

/** The running action, else the invitation being created, else `null`. */
export function devicesPanelBusy(state: DevicesPanelActivity): DevicesPanelBusy | null {
  if (state.action.phase === "running") return state.action.kind;
  return state.invite.phase === "creating" ? "invite" : null;
}

/** Whether a pairing invitation is being created, whatever else runs beside it. */
export function devicesPanelInviting(state: DevicesPanelActivity): boolean {
  return state.invite.phase === "creating";
}

/** The confirmation dialog the panel shows; a removal names the device it would remove. */
export type DevicesPanelConfirmation =
  | { kind: "network" }
  | { kind: "networkRevoke" }
  | { kind: "remove"; deviceId: string }
  | { kind: "recover" }
  | { kind: "resetSync" }
  | { kind: "firstCopy" }
  /** A phone that holds data confirms that the synced vault replaces it before it joins with `code`. */
  | { kind: "joinAndCopy"; code: string }
  | { kind: "pause" };
