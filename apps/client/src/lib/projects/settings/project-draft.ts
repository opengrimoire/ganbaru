import type { EventColor } from "$lib/calendar/types";
import { DEFAULT_POMODORO_PRESET_KEY, type PomodoroPresetKey } from "$lib/pomodoro/rhythm";
import {
  PROJECT_DEFAULT_CUSTOM_POMODORO,
  projectCustomPomodoroFromDefaults,
  type ProjectDefaultIdleSettingsSource,
  type ProjectDefaultPomodoroMode,
} from "$lib/projects/default-pomodoro";
import {
  PROJECT_MAX_DURATION_MINUTES,
  type ProjectDefaultEventTimeMode,
} from "./duration";
import { pictureIconsEqual, type PictureIcon } from "$lib/profile/picture-icon";
import { projectIconUpdate, projectImagesEqual, projectImageUpdate } from "$lib/projects/image";
import {
  type EventDefaultFields,
  type EventDefaultValues,
  type Project,
  type ProjectImage,
  type ProjectLifecycleChange,
  type ProjectLifecycleStatus,
  type ProjectUpdate,
} from "$lib/projects/types";
import {
  DEFAULT_FOCUS_IDLE_PAUSE_ON_EVENT_CREATE,
  DEFAULT_FOCUS_IDLE_THRESHOLD_MINUTES,
  type FocusIdleThresholdMinutes,
} from "$lib/stores/preference-options";

/** `group_unavailable` means the chosen group disappeared; no group at all is a valid choice. */
export type ProjectDraftError =
  | "name_required"
  | "group_unavailable"
  | "invalid_duration";

export type ProjectDraftResult<T> =
  | { ok: true; value: T }
  | { ok: false; error: ProjectDraftError };

/** The editable form of the settings a new event copies. */
export interface EventDefaultsDraft {
  defaultEventName: string;
  defaultEventTimeMode: ProjectDefaultEventTimeMode;
  defaultEventDurationMinutes: string;
  defaultPomodoroMode: ProjectDefaultPomodoroMode;
  defaultPomodoroPresetKey: PomodoroPresetKey;
  defaultPomodoroFocusMinutes: number;
  defaultPomodoroShortBreakMinutes: number;
  defaultPomodoroLongBreakMinutes: number;
  defaultPomodoroLongBreakAfterFocusCount: number;
  defaultIdleSettingsSource: ProjectDefaultIdleSettingsSource;
  defaultIdlePauseEnabled: boolean;
  defaultIdleThresholdMinutes: FocusIdleThresholdMinutes;
}

export interface ProjectDraft extends EventDefaultsDraft {
  /** The chosen group, or `null` to keep the project outside every group. */
  groupId: string | null;
  name: string;
  image: ProjectImage | undefined;
  icon: PictureIcon | undefined;
  status: ProjectLifecycleStatus;
  /** The status the draft was opened with, which a status change expects the project still has. */
  openedStatus: ProjectLifecycleStatus;
  color: EventColor | undefined;
  focusPlaylistId: string;
  breakPlaylistId: string;
}

export interface ProjectDraftUpdateInput {
  project: Project;
  draft: ProjectDraft;
  visibleGroupIds: ReadonlySet<string>;
}

export function emptyProjectDraft(): ProjectDraft {
  return {
    groupId: null,
    name: "",
    image: undefined,
    icon: undefined,
    status: "active",
    openedStatus: "active",
    color: undefined,
    defaultEventName: "",
    defaultEventTimeMode: "timed",
    defaultEventDurationMinutes: "60",
    defaultPomodoroMode: "preset",
    defaultPomodoroPresetKey: DEFAULT_POMODORO_PRESET_KEY,
    defaultPomodoroFocusMinutes: PROJECT_DEFAULT_CUSTOM_POMODORO.focusDurationMinutes,
    defaultPomodoroShortBreakMinutes: PROJECT_DEFAULT_CUSTOM_POMODORO.shortBreakMinutes,
    defaultPomodoroLongBreakMinutes: PROJECT_DEFAULT_CUSTOM_POMODORO.longBreakMinutes,
    defaultPomodoroLongBreakAfterFocusCount: PROJECT_DEFAULT_CUSTOM_POMODORO.longBreakAfterFocusCount,
    defaultIdleSettingsSource: "global",
    defaultIdlePauseEnabled: DEFAULT_FOCUS_IDLE_PAUSE_ON_EVENT_CREATE,
    defaultIdleThresholdMinutes: DEFAULT_FOCUS_IDLE_THRESHOLD_MINUTES,
    focusPlaylistId: "",
    breakPlaylistId: "",
  };
}

/** The editable form of saved event defaults. */
export function eventDefaultsDraft(defaults: EventDefaultValues): EventDefaultsDraft {
  const customPomodoro = projectCustomPomodoroFromDefaults(defaults);
  return {
    defaultEventName: defaults.defaultEventName ?? "",
    defaultEventTimeMode: defaults.defaultEventTimeMode,
    defaultEventDurationMinutes: String(defaults.defaultEventDurationMinutes ?? ""),
    defaultPomodoroMode: defaults.defaultPomodoroMode,
    defaultPomodoroPresetKey: defaults.defaultPomodoroPresetKey ?? DEFAULT_POMODORO_PRESET_KEY,
    defaultPomodoroFocusMinutes: customPomodoro.focusDurationMinutes,
    defaultPomodoroShortBreakMinutes: customPomodoro.shortBreakMinutes,
    defaultPomodoroLongBreakMinutes: customPomodoro.longBreakMinutes,
    defaultPomodoroLongBreakAfterFocusCount: customPomodoro.longBreakAfterFocusCount,
    defaultIdleSettingsSource: defaults.defaultIdleSettingsSource,
    defaultIdlePauseEnabled: defaults.defaultIdlePauseEnabled,
    defaultIdleThresholdMinutes: defaults.defaultIdleThresholdMinutes,
  };
}

export function projectDraftFromProject(project: Project): ProjectDraft {
  return {
    groupId: project.groupId,
    name: project.name,
    image: project.image,
    icon: project.icon,
    status: project.status,
    openedStatus: project.status,
    color: project.color,
    ...eventDefaultsDraft(project),
    focusPlaylistId: project.focusPlaylistId ?? "",
    breakPlaylistId: project.breakPlaylistId ?? "",
  };
}

/** Whether the draft holds event defaults that differ from the saved ones. */
export function eventDefaultsDraftDirty(defaults: EventDefaultValues, draft: EventDefaultsDraft): boolean {
  return draft.defaultEventName !== (defaults.defaultEventName ?? "")
    || draft.defaultEventTimeMode !== defaults.defaultEventTimeMode
    || draft.defaultEventDurationMinutes !== String(defaults.defaultEventDurationMinutes ?? "")
    || pomodoroDraftDirty(defaults, draft)
    || idleDraftDirty(defaults, draft);
}

export function projectDraftDirty(
  project: Project,
  draft: ProjectDraft,
): boolean {
  return draft.name !== project.name
    || draft.groupId !== project.groupId
    || !projectImagesEqual(draft.image, project.image)
    || !pictureIconsEqual(draft.icon, project.icon)
    || draft.status !== draft.openedStatus
    || draft.color !== project.color
    || eventDefaultsDraftDirty(project, draft)
    || draft.focusPlaylistId !== (project.focusPlaylistId ?? "")
    || draft.breakPlaylistId !== (project.breakPlaylistId ?? "");
}

/**
 * The lifecycle move a saved draft asks for, or `null` when its status is the one it was opened
 * with. The move expects the opened status, so a status another window changed meanwhile is
 * refused instead of overwritten.
 */
export function projectLifecycleChangeFromDraft(projectId: string, draft: ProjectDraft): ProjectLifecycleChange | null {
  if (draft.status === draft.openedStatus) return null;
  return { projectId, expected: draft.openedStatus, next: draft.status };
}

/** The fields that save a draft's event defaults, or why the draft cannot be saved. */
export function eventDefaultFieldsFromDraft(draft: EventDefaultsDraft): ProjectDraftResult<EventDefaultFields> {
  const duration = projectSettingsProjectDurationFromDraft(draft);
  if (!duration.ok) return duration;
  const defaultPomodoroCustom = projectSettingsProjectPomodoroCustomDraft(draft);
  return {
    ok: true,
    value: {
      defaultEventName: normalizeOptionalText(draft.defaultEventName),
      defaultEventTimeMode: draft.defaultEventTimeMode,
      defaultEventDurationMinutes: duration.value,
      defaultPomodoroMode: draft.defaultPomodoroMode,
      defaultPomodoroPresetKey: draft.defaultPomodoroMode === "preset"
        ? draft.defaultPomodoroPresetKey
        : null,
      defaultPomodoroFocusMinutes: draft.defaultPomodoroMode === "custom"
        ? defaultPomodoroCustom.focusDurationMinutes
        : null,
      defaultPomodoroShortBreakMinutes: draft.defaultPomodoroMode === "custom"
        ? defaultPomodoroCustom.shortBreakMinutes
        : null,
      defaultPomodoroLongBreakMinutes: draft.defaultPomodoroMode === "custom"
        ? defaultPomodoroCustom.longBreakMinutes
        : null,
      defaultPomodoroLongBreakAfterFocusCount: draft.defaultPomodoroMode === "custom"
        ? defaultPomodoroCustom.longBreakAfterFocusCount
        : null,
      defaultIdleSettingsSource: draft.defaultIdleSettingsSource,
      defaultIdlePauseEnabled: draft.defaultIdlePauseEnabled,
      defaultIdleThresholdMinutes: draft.defaultIdleThresholdMinutes,
    },
  };
}

export function projectUpdateFromDraft(
  input: ProjectDraftUpdateInput,
): ProjectDraftResult<ProjectUpdate> {
  const name = input.draft.name.trim();
  const groupId = input.draft.groupId;
  if (!name) return { ok: false, error: "name_required" };
  if (groupId !== null && !input.visibleGroupIds.has(groupId)) return { ok: false, error: "group_unavailable" };
  const defaults = eventDefaultFieldsFromDraft(input.draft);
  if (!defaults.ok) return defaults;
  return {
    ok: true,
    value: {
      id: input.project.id,
      groupId,
      name,
      image: projectImageUpdate(input.draft.image),
      icon: projectIconUpdate(input.draft.icon),
      color: input.draft.color ?? null,
      placement: groupId === input.project.groupId ? undefined : { kind: "end" },
      ...defaults.value,
      focusPlaylistId: normalizeOptionalIdentifier(input.draft.focusPlaylistId),
      breakPlaylistId: normalizeOptionalIdentifier(input.draft.breakPlaylistId),
      workEnvironmentId: input.project.workEnvironmentId ?? null,
      blockerRulesetId: input.project.blockerRulesetId ?? null,
    },
  };
}

function pomodoroDraftDirty(
  defaults: EventDefaultValues,
  draft: EventDefaultsDraft,
): boolean {
  if (draft.defaultPomodoroMode !== defaults.defaultPomodoroMode) return true;
  if (draft.defaultPomodoroMode === "preset") {
    return draft.defaultPomodoroPresetKey !== (defaults.defaultPomodoroPresetKey ?? DEFAULT_POMODORO_PRESET_KEY);
  }
  if (draft.defaultPomodoroMode === "custom") {
    const customPomodoro = projectCustomPomodoroFromDefaults(defaults);
    return draft.defaultPomodoroFocusMinutes !== customPomodoro.focusDurationMinutes
      || draft.defaultPomodoroShortBreakMinutes !== customPomodoro.shortBreakMinutes
      || draft.defaultPomodoroLongBreakMinutes !== customPomodoro.longBreakMinutes
      || draft.defaultPomodoroLongBreakAfterFocusCount !== customPomodoro.longBreakAfterFocusCount;
  }
  return false;
}

function idleDraftDirty(
  defaults: EventDefaultValues,
  draft: EventDefaultsDraft,
): boolean {
  return draft.defaultIdleSettingsSource !== defaults.defaultIdleSettingsSource
    || draft.defaultIdlePauseEnabled !== defaults.defaultIdlePauseEnabled
    || draft.defaultIdleThresholdMinutes !== defaults.defaultIdleThresholdMinutes;
}

function projectSettingsProjectPomodoroCustomDraft(draft: EventDefaultsDraft) {
  return {
    focusDurationMinutes: draft.defaultPomodoroFocusMinutes,
    shortBreakMinutes: draft.defaultPomodoroShortBreakMinutes,
    longBreakMinutes: draft.defaultPomodoroLongBreakMinutes,
    longBreakAfterFocusCount: draft.defaultPomodoroLongBreakAfterFocusCount,
  };
}

function projectSettingsProjectDurationFromDraft(
  draft: EventDefaultsDraft,
): ProjectDraftResult<number | null> {
  if (draft.defaultEventTimeMode === "all_day") return { ok: true, value: null };
  if (!draft.defaultEventDurationMinutes.trim()) return { ok: true, value: null };
  const parsed = Number(draft.defaultEventDurationMinutes.trim());
  if (
    !Number.isInteger(parsed)
    || parsed <= 0
    || parsed > PROJECT_MAX_DURATION_MINUTES
  ) {
    return { ok: false, error: "invalid_duration" };
  }
  return { ok: true, value: parsed };
}

function normalizeOptionalIdentifier(value: string): string | null {
  const trimmed = value.trim();
  return trimmed || null;
}

function normalizeOptionalText(value: string): string | null {
  const trimmed = value.trim();
  return trimmed || null;
}
