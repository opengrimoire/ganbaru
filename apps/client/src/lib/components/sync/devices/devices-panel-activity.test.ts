import { describe, expect, it } from "vitest";
import {
  IDLE_DEVICES_PANEL_ACTIVITY,
  devicesPanelBusy,
  initialDevicesPanelActivity,
  transitionDevicesPanelActivity,
  type DevicesPanelActivity,
} from "./devices-panel-activity";

function inviting(state: DevicesPanelActivity, request: number): DevicesPanelActivity {
  return transitionDevicesPanelActivity(state, { type: "inviteStarted", request });
}

function running(state: DevicesPanelActivity, kind: "status" | "remove" | "network", request: number): DevicesPanelActivity {
  return transitionDevicesPanelActivity(state, { type: "actionStarted", kind, request });
}

describe("transitionDevicesPanelActivity", () => {
  it("keeps a removal busy when the invitation created beside it finishes first", () => {
    const both = running(inviting(IDLE_DEVICES_PANEL_ACTIVITY, 1), "remove", 2);
    expect(devicesPanelBusy(both)).toBe("remove");
    const inviteDone = transitionDevicesPanelActivity(both, { type: "inviteFinished", request: 1 });
    expect(devicesPanelBusy(inviteDone)).toBe("remove");
    const idle = transitionDevicesPanelActivity(inviteDone, { type: "actionFinished", request: 2 });
    expect(devicesPanelBusy(idle)).toBeNull();
  });

  it("reports the invitation as busy once the action beside it finishes", () => {
    const both = running(inviting(IDLE_DEVICES_PANEL_ACTIVITY, 1), "network", 2);
    const actionDone = transitionDevicesPanelActivity(both, { type: "actionFinished", request: 2 });
    expect(devicesPanelBusy(actionDone)).toBe("invite");
  });

  it("ignores the end of an action that a later one replaced", () => {
    const first = running(IDLE_DEVICES_PANEL_ACTIVITY, "network", 1);
    const second = running(first, "remove", 2);
    expect(transitionDevicesPanelActivity(second, { type: "actionFinished", request: 1 })).toBe(second);
    expect(devicesPanelBusy(second)).toBe("remove");
  });

  it("ignores the end of an invitation that a later one replaced", () => {
    const second = inviting(inviting(IDLE_DEVICES_PANEL_ACTIVITY, 1), 2);
    expect(transitionDevicesPanelActivity(second, { type: "inviteFinished", request: 1 })).toBe(second);
    expect(devicesPanelBusy(transitionDevicesPanelActivity(second, { type: "inviteFinished", request: 2 }))).toBeNull();
  });

  it("ignores ends when nothing runs", () => {
    expect(transitionDevicesPanelActivity(IDLE_DEVICES_PANEL_ACTIVITY, { type: "actionFinished", request: 1 }))
      .toBe(IDLE_DEVICES_PANEL_ACTIVITY);
    expect(transitionDevicesPanelActivity(IDLE_DEVICES_PANEL_ACTIVITY, { type: "inviteFinished", request: 1 }))
      .toBe(IDLE_DEVICES_PANEL_ACTIVITY);
  });

  it("starts busy reading status when no status is cached, until the first read replaces the placeholder", () => {
    expect(devicesPanelBusy(initialDevicesPanelActivity(true))).toBeNull();
    const placeholder = initialDevicesPanelActivity(false);
    expect(devicesPanelBusy(placeholder)).toBe("status");
    const reading = running(placeholder, "status", 1);
    expect(devicesPanelBusy(transitionDevicesPanelActivity(reading, { type: "actionFinished", request: 1 }))).toBeNull();
  });
});
