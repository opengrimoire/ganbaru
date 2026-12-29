// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import ProjectSettingsDefaultsSection from "./ProjectSettingsDefaultsSection.svelte";

let component: ReturnType<typeof mount> | undefined;

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
});

/** Mounts the defaults of a project with its own idle settings and returns its idle pause switch. */
async function idlePauseSwitch(enabled: boolean): Promise<HTMLButtonElement> {
  component = mount(ProjectSettingsDefaultsSection, {
    target: document.body,
    props: {
      pomodoroOptions: [],
      pomodoroPresetLabel: (preset) => preset,
      projectDefaultEventNameDraft: "",
      eventColor: undefined,
      avatarEventColor: 2,
      eventColorResetLabel: "Use the avatar color",
      onEventColorChange: vi.fn(),
      projectEventTimeModeDraft: "timed",
      projectDurationDraft: "",
      projectPomodoroModeDraft: "none",
      projectPomodoroPresetDraft: "balanced",
      projectPomodoroFocusDraft: 25,
      projectPomodoroShortBreakDraft: 5,
      projectPomodoroLongBreakDraft: 15,
      projectPomodoroLongBreakAfterFocusDraft: 4,
      projectIdleSettingsSourceDraft: "custom",
      projectIdlePauseEnabledDraft: enabled,
      projectIdleThresholdMinutesDraft: 5,
      musicAssignments: [],
      musicPlaylists: [],
      onMusicAssignmentsChange: vi.fn(),
      onRetryMusicAssignments: vi.fn(),
      musicAssignmentsAvailable: false,
    },
  });
  await tick();
  return document.querySelector<HTMLButtonElement>('[role="switch"][aria-label="Pause when idle"]')!;
}

function checked(control: HTMLButtonElement): boolean {
  return control.getAttribute("aria-checked") === "true";
}

async function press(label: string): Promise<void> {
  const button = [...document.querySelectorAll<HTMLButtonElement>(".confirm-dialog button")]
    .find((entry) => entry.textContent?.trim().startsWith(label));
  button!.click();
  await tick();
}

describe("project idle pause default", () => {
  it("turns off only after the confirmation", async () => {
    const control = await idlePauseSwitch(true);
    control.click();
    await tick();
    expect(checked(control)).toBe(true);
    await press("Turn off");
    expect(checked(control)).toBe(false);
    expect(document.querySelector(".confirm-dialog")).toBeNull();
  });

  it("stays on when the confirmation is declined", async () => {
    const control = await idlePauseSwitch(true);
    control.click();
    await tick();
    await press("Keep on");
    expect(checked(control)).toBe(true);
    expect(document.querySelector(".confirm-dialog")).toBeNull();
  });

  it("turns on without asking", async () => {
    const control = await idlePauseSwitch(false);
    control.click();
    await tick();
    expect(checked(control)).toBe(true);
    expect(document.querySelector(".confirm-dialog")).toBeNull();
  });
});
