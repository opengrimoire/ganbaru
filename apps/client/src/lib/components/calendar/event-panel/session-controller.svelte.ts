import type {
  AttendeeStatus,
  CalendarEvent,
  EventAttendee,
  EventColor,
  EventOrganizer,
  EventStatus,
  EventTransparency,
  EventVisibility,
  GeoCoordinates,
  RecurrenceConfig,
  RecurringScope,
} from "$lib/calendar/types";
import { eventPlace, eventPlaceIds, NO_EVENT_PLACE, sameEventPlace, type EventPlace } from "$lib/calendar/event-place";
import { personalEventColor } from "$lib/projects/event-default-color";
import { defaultEventNameForPlace, eventDefaultsForPlace } from "$lib/projects/event-defaults";
import type { EventDefaults, EventDefaultValues, Project, ProjectGroup } from "$lib/projects/types";
import type { CalendarTimeFormat } from "$lib/stores/preference-options";
import {
  projectDefaultIdleTimeoutMinutes,
  projectDefaultPomodoroConfig,
} from "$lib/projects/default-pomodoro";
import {
  projectAllDayDefaultForSelection,
  projectDefaultEventTitleForSelection,
  projectDurationDefaultForSelection,
} from "$lib/calendar/event-panel-utils";
import {
  buildEventPanelChangesPayload,
  buildEventPanelHeavyInitPayload,
  buildEventPanelPomodoroConfig,
  buildEventPanelSaveData,
  collectEventPanelNotifications,
  type EventPanelPayloadInput,
  type PanelSaveData,
} from "./payloads";
import { hasMeetingState } from "$lib/calendar/meeting-state";
import { UNSET_MUSIC_OUTPUT_DEVICE, type MusicOutputDevice } from "$lib/music/output-device";
import {
  COUNT_PRESET_RHYTHMS,
  DEFAULT_POMODORO_PRESET_KEY,
  type SequencePomodoroRhythmStep,
} from "$lib/pomodoro/rhythm";
import { EventPanelDateTimeController } from "./date-time-controller.svelte";

type PomodoroPreset = "adaptive" | "creative" | "balanced" | "deep" | "extended" | "custom";

const DEFAULT_PRESET_RHYTHM = COUNT_PRESET_RHYTHMS[DEFAULT_POMODORO_PRESET_KEY];

export interface EventPanelSessionProjects {
  readonly projects: readonly Project[];
  readonly eventDefaults: readonly EventDefaults[];
  projectById(id: string | undefined): Project | undefined;
  groupById(id: string | undefined): ProjectGroup | undefined;
}

export interface EventPanelSessionOptions {
  projects: EventPanelSessionProjects;
  controlsDisabled: () => boolean;
  lockStartControls: () => boolean;
  timeFormat: () => CalendarTimeFormat;
  mode: () => "create" | "edit";
  preferences: () => {
    idlePauseEnabled: boolean;
    idleThresholdMinutes: number;
  };
  onChange: () => ((data: Partial<CalendarEvent>) => void) | undefined;
}

export interface EventPanelHeavyLoadToken {
  generation: number;
  openedEventId: string;
  place: EventPlace;
}

export function eventPanelHeavyLookupId(event: Pick<CalendarEvent, "id" | "recurringParentId">): string {
  return event.recurringParentId ?? event.id;
}

/** Owns all editable EventPanel draft state and deterministic draft transitions. */
export class EventPanelSessionController {
  title = $state("");
  startTime = $state("");
  endTime = $state("");
  startDate = $state("");
  endDate = $state("");
  color = $state<EventColor>();
  /** Project or group the event belongs to, if any. */
  place = $state.raw<EventPlace>(NO_EVENT_PLACE);
  environmentId = $state<string>();
  playlistId = $state<string>();
  /** Kind of device that plays the music of the event. */
  musicOutputDevice = $state<MusicOutputDevice>(UNSET_MUSIC_OUTPUT_DEVICE);
  description = $state("");
  scope = $state<RecurringScope>("this");
  allDay = $state(false);
  location = $state("");
  eventUrl = $state("");
  transparency = $state<EventTransparency>("opaque");
  eventStatus = $state<EventStatus>("confirmed");
  visibility = $state<EventVisibility>("private");
  meetingEnabled = $state(false);
  attendees = $state<EventAttendee[]>([]);
  localParticipationStatus = $state<AttendeeStatus>();
  guestCanModify = $state(false);
  guestCanInviteOthers = $state(true);
  guestCanSeeOtherGuests = $state(true);
  organizer = $state<EventOrganizer>();
  geo = $state<GeoCoordinates>();
  rdate = $state<string[]>();
  pomodoroEnabled = $state(false);
  pomodoroPreset = $state<PomodoroPreset>(DEFAULT_POMODORO_PRESET_KEY);
  focusDurationMinutes = $state(DEFAULT_PRESET_RHYTHM.focusDurationMinutes);
  shortBreakMinutes = $state(DEFAULT_PRESET_RHYTHM.shortBreakMinutes);
  longBreakMinutes = $state(DEFAULT_PRESET_RHYTHM.longBreakMinutes);
  longBreakAfterFocusCount = $state(DEFAULT_PRESET_RHYTHM.longBreakAfterFocusCount);
  customRhythmMode = $state<"simple" | "sequence">("simple");
  sequenceSteps = $state<SequencePomodoroRhythmStep[]>([]);
  idleTimeoutEnabled = $state(true);
  idleTimeoutMinutesDraft = $state(3);
  notificationsEnabled = $state(false);
  selectedNotificationMinutes = $state(new Set<number>());
  customNotifications = $state<{ amount: number; unit: number }[]>([]);
  recurrence = $state<RecurrenceConfig>();
  initialized = $state(false);
  fullEvent = $state<CalendarEvent | null>(null);
  savePending = $state(false);
  lastInitKey = "";
  lastFullKey = "";
  lastHeavyAppliedKey = "";
  private heavyLoadGeneration = 0;
  private heavyLoadFailedState = $state(false);
  private titleShortened = $state(false);
  private locationShortened = $state(false);
  private titleRestored = false;
  private locationRestored = false;

  readonly dateTime: EventPanelDateTimeController;

  constructor(private readonly options: EventPanelSessionOptions) {
    this.idleTimeoutMinutesDraft = options.preferences().idleThresholdMinutes;
    this.dateTime = new EventPanelDateTimeController({
      draft: this,
      controlsDisabled: options.controlsDisabled,
      lockStartControls: options.lockStartControls,
      timeFormat: options.timeFormat,
      emitChange: () => this.emitChange(),
    });
  }

  /** Whether the title draft is a shortened window value the full event has yet to replace. */
  get titleEditBlocked(): boolean {
    return this.titleShortened;
  }

  /** Whether the location draft is a shortened window value the full event has yet to replace. */
  get locationEditBlocked(): boolean {
    return this.locationShortened;
  }

  get timedSectionsVisible(): boolean {
    return !this.allDay;
  }

  get idleTimeoutMinutesForPayload(): number | null {
    return this.idleTimeoutEnabled ? this.idleTimeoutMinutesDraft : null;
  }

  beginInitialization(key: string): boolean {
    if (key === this.lastInitKey) return false;
    this.lastInitKey = key;
    this.lastHeavyAppliedKey = "";
    this.savePending = false;
    this.initialized = false;
    return true;
  }

  applyDefaultIdleTimeoutPreference(): void {
    const defaults = this.options.preferences();
    this.idleTimeoutEnabled = defaults.idlePauseEnabled;
    this.idleTimeoutMinutesDraft = defaults.idleThresholdMinutes;
  }

  globalFocusIdleDefaults(): { idlePauseEnabled: boolean; idleThresholdMinutes: number } {
    return this.options.preferences();
  }

  /** Selects the default preset and copies its rhythm into the Focus fields. */
  applyDefaultPomodoroPreset(): void {
    this.pomodoroPreset = DEFAULT_POMODORO_PRESET_KEY;
    this.focusDurationMinutes = DEFAULT_PRESET_RHYTHM.focusDurationMinutes;
    this.shortBreakMinutes = DEFAULT_PRESET_RHYTHM.shortBreakMinutes;
    this.longBreakMinutes = DEFAULT_PRESET_RHYTHM.longBreakMinutes;
    this.longBreakAfterFocusCount = DEFAULT_PRESET_RHYTHM.longBreakAfterFocusCount;
  }

  applyPomodoroConfigDraft(
    config: CalendarEvent["pomodoroConfig"],
    fallbackEnabled: boolean,
  ): void {
    this.pomodoroEnabled = !!config || fallbackEnabled;
    if (!config) {
      this.applyDefaultPomodoroPreset();
      this.customRhythmMode = "simple";
      this.sequenceSteps = [{
        focusDurationMinutes: 40,
        breakPhase: "short_break",
        breakDurationMinutes: 5,
      }];
      this.applyDefaultIdleTimeoutPreference();
      return;
    }

    this.pomodoroPreset = config.rhythmSource === "preset" && config.presetKey
      ? config.presetKey
      : "custom";
    if (config.rhythm.kind === "count") {
      this.focusDurationMinutes = config.rhythm.focusDurationMinutes;
      this.shortBreakMinutes = config.rhythm.shortBreakMinutes;
      this.longBreakMinutes = config.rhythm.longBreakMinutes;
      this.longBreakAfterFocusCount = config.rhythm.longBreakAfterFocusCount;
      this.customRhythmMode = "simple";
      this.sequenceSteps = [{
        focusDurationMinutes: config.rhythm.focusDurationMinutes,
        breakPhase: "short_break",
        breakDurationMinutes: config.rhythm.shortBreakMinutes,
      }];
    } else {
      const firstStep = config.rhythm.steps[0] ?? {
        focusDurationMinutes: COUNT_PRESET_RHYTHMS.adaptive.focusDurationMinutes,
        breakPhase: "short_break" as const,
        breakDurationMinutes: COUNT_PRESET_RHYTHMS.adaptive.shortBreakMinutes,
      };
      this.focusDurationMinutes = firstStep.focusDurationMinutes;
      this.shortBreakMinutes = firstStep.breakPhase === "short_break"
        ? firstStep.breakDurationMinutes
        : COUNT_PRESET_RHYTHMS.adaptive.shortBreakMinutes;
      this.longBreakMinutes = firstStep.breakPhase === "long_break"
        ? firstStep.breakDurationMinutes
        : COUNT_PRESET_RHYTHMS.adaptive.longBreakMinutes;
      this.longBreakAfterFocusCount = config.rhythm.steps.length;
      this.customRhythmMode = "sequence";
      this.sequenceSteps = config.rhythm.steps.map((step) => ({ ...step }));
    }
    this.idleTimeoutEnabled = config.idleTimeoutMinutes !== null;
    this.idleTimeoutMinutesDraft = config.idleTimeoutMinutes
      ?? this.options.preferences().idleThresholdMinutes;
  }

  initializeEdit(event: CalendarEvent): void {
    this.title = event.title;
    this.titleShortened = event.windowTitleShortened === true;
    this.titleRestored = false;
    this.assignTimes(event.start, event.end);
    this.color = event.color;
    this.place = eventPlace(event);
    this.environmentId = event.environmentId;
    this.playlistId = event.playlistId;
    this.musicOutputDevice = event.musicOutputDevice ?? UNSET_MUSIC_OUTPUT_DEVICE;
    this.recurrence = event.recurrence ? { ...event.recurrence } : undefined;
    this.allDay = event.allDay ?? false;
    this.dateTime.resetAllDayStash();
    this.location = event.location ?? "";
    this.locationShortened = event.windowLocationShortened === true;
    this.locationRestored = false;
    this.transparency = event.transparency ?? "opaque";
    this.eventStatus = event.status ?? "confirmed";
    this.rdate = event.rdate;
    this.description = event.description ?? "";
    this.eventUrl = event.url ?? "";
    this.visibility = event.visibility ?? "public";
    this.organizer = event.organizer;
    this.attendees = event.attendees ? [...event.attendees] : [];
    this.localParticipationStatus = event.localParticipationStatus;
    this.guestCanModify = event.guestPermissions?.canModify ?? false;
    this.guestCanInviteOthers = event.guestPermissions?.canInviteOthers ?? true;
    this.guestCanSeeOtherGuests = event.guestPermissions?.canSeeOtherGuests ?? true;
    this.geo = event.geo;
    this.meetingEnabled = hasMeetingState(event);
    this.applyPomodoroConfigDraft(event.pomodoroConfig, false);
    this.applyNotifications(event.notifications ?? []);
  }

  initializeCreate(
    createData: Partial<CalendarEvent>,
    fallbackStart: string,
    fallbackEnd: string,
    initialAllDay: boolean,
  ): void {
    const initialStart = createData.start ?? fallbackStart;
    const initialEnd = createData.end ?? fallbackEnd;
    this.titleShortened = false;
    this.locationShortened = false;
    this.titleRestored = false;
    this.locationRestored = false;
    this.title = createData.title ?? "";
    this.assignTimes(initialStart, initialEnd);
    this.color = createData.color;
    this.place = eventPlace(createData);
    this.environmentId = createData.environmentId;
    this.playlistId = createData.playlistId;
    this.musicOutputDevice = createData.musicOutputDevice ?? UNSET_MUSIC_OUTPUT_DEVICE;
    this.description = createData.description ?? "";
    this.recurrence = createData.recurrence ? { ...createData.recurrence } : undefined;
    // A present key without a config means the defaults of the event turn Focus off.
    const focusChosenOff = "pomodoroConfig" in createData && !(createData.allDay ?? initialAllDay);
    this.applyPomodoroConfigDraft(createData.pomodoroConfig, !focusChosenOff);
    this.applyNotifications(createData.notifications ?? [0]);
    this.allDay = createData.allDay ?? initialAllDay;
    this.dateTime.resetAllDayStash();
    this.location = createData.location ?? "";
    this.eventUrl = createData.url ?? "";
    this.transparency = createData.transparency ?? "opaque";
    this.eventStatus = createData.status ?? "confirmed";
    this.visibility = createData.visibility ?? "private";
    this.organizer = undefined;
    this.attendees = createData.attendees ? [...createData.attendees] : [];
    this.localParticipationStatus = createData.localParticipationStatus;
    this.guestCanModify = false;
    this.guestCanInviteOthers = true;
    this.guestCanSeeOtherGuests = true;
    this.geo = undefined;
    this.rdate = undefined;
    this.meetingEnabled = false;
  }

  beginHeavyLoad(openedEventId: string): EventPanelHeavyLoadToken {
    this.heavyLoadGeneration += 1;
    this.lastFullKey = openedEventId;
    this.fullEvent = null;
    this.heavyLoadFailedState = false;
    return {
      generation: this.heavyLoadGeneration,
      openedEventId,
      place: this.place,
    };
  }

  cancelHeavyLoad(): void {
    this.heavyLoadGeneration += 1;
    this.lastFullKey = "";
    this.fullEvent = null;
    this.heavyLoadFailedState = false;
  }

  /** Increments on each retry request so the panel restarts the full load for the same event. */
  heavyLoadAttempt = $state(0);

  /** Whether the current full load failed, which leaves the heavy sections and any shortened text unavailable. */
  get heavyLoadFailed(): boolean {
    return this.heavyLoadFailedState;
  }

  /** Records a failed full load when the token is still current. */
  failHeavyLoad(token: EventPanelHeavyLoadToken): boolean {
    if (!this.isCurrentHeavyLoad(token)) return false;
    this.heavyLoadFailedState = true;
    return true;
  }

  /** Requests a new full load for the open event. */
  retryHeavyLoad(): void {
    this.heavyLoadFailedState = false;
    this.lastFullKey = "";
    this.heavyLoadAttempt += 1;
  }

  private isCurrentHeavyLoad(token: EventPanelHeavyLoadToken): boolean {
    return token.generation === this.heavyLoadGeneration && token.openedEventId === this.lastFullKey;
  }

  completeHeavyLoad(token: EventPanelHeavyLoadToken, fullEvent: CalendarEvent): boolean {
    if (!this.isCurrentHeavyLoad(token)) return false;
    this.fullEvent = fullEvent;
    this.applyHeavyEvent(fullEvent, !sameEventPlace(this.place, token.place));
    return true;
  }

  applyHeavyEvent(fullEvent: CalendarEvent, preservePlace = false): void {
    if (this.titleShortened) {
      this.titleRestored = fullEvent.title !== this.title;
      this.title = fullEvent.title;
    }
    this.titleShortened = false;
    const fullLocation = fullEvent.location ?? "";
    if (this.locationShortened) {
      this.locationRestored = fullLocation !== this.location;
      this.location = fullLocation;
    }
    this.locationShortened = false;
    this.description = fullEvent.description ?? "";
    if (!preservePlace) {
      this.place = eventPlace(fullEvent);
      this.environmentId = fullEvent.environmentId;
      this.playlistId = fullEvent.playlistId;
    }
    this.eventUrl = fullEvent.url ?? "";
    this.visibility = fullEvent.visibility ?? "public";
    this.organizer = fullEvent.organizer;
    this.attendees = fullEvent.attendees ? [...fullEvent.attendees] : [];
    this.localParticipationStatus = fullEvent.localParticipationStatus;
    this.guestCanModify = fullEvent.guestPermissions?.canModify ?? false;
    this.guestCanInviteOthers = fullEvent.guestPermissions?.canInviteOthers ?? true;
    this.guestCanSeeOtherGuests = fullEvent.guestPermissions?.canSeeOtherGuests ?? true;
    this.geo = fullEvent.geo;
    this.meetingEnabled = hasMeetingState(fullEvent);
  }

  syncExternalTimes(start: string, end: string): void {
    if (this.dateTime.isEditing) return;
    this.assignTimes(start, end);
  }

  /**
   * Moves the draft to a project, a group, or neither, and copies the event defaults saved for that place. Taking an
   * existing event out of its project or group only clears it.
   */
  handlePlaceSelect(place: EventPlace): void {
    const previousDefaultName = this.options.mode() === "create"
      ? defaultEventNameForPlace(this.options.projects, this.place)
      : null;
    this.place = place;
    const project = place.kind === "project" ? this.options.projects.projectById(place.id) : undefined;
    this.environmentId = project?.workEnvironmentId;
    this.playlistId = project?.focusPlaylistId;
    const owner = place.kind === "group" ? this.options.projects.groupById(place.id) : project;
    const appliesDefaults = place.kind !== "none" || this.options.mode() === "create";
    // The color the person chose for the place wins over the color of its avatar.
    const personalColor = appliesDefaults ? personalEventColor(place) : undefined;
    if (personalColor !== undefined) this.color = personalColor;
    else if (owner) this.color = owner.color;
    // A name the previous place filled in was not typed, so it leaves with that place.
    if (previousDefaultName !== null && this.title === previousDefaultName) this.title = "";
    if (appliesDefaults) {
      this.title = projectDefaultEventTitleForSelection({
        currentTitle: this.title,
        defaultEventName: defaultEventNameForPlace(this.options.projects, place),
      });
    }
    const defaults = appliesDefaults ? eventDefaultsForPlace(this.options.projects, place) : undefined;
    if (defaults) this.applyEventDefaults(defaults);
    this.emitChange();
  }

  private applyEventDefaults(defaults: EventDefaultValues): void {
    const activeEdit = this.options.mode() === "edit" && this.options.lockStartControls();
    if (projectAllDayDefaultForSelection({
      mode: this.options.mode(),
      allDay: this.allDay,
      activeEdit,
      defaultEventTimeMode: defaults.defaultEventTimeMode,
      defaultEventDurationMinutes: defaults.defaultEventDurationMinutes,
    })) {
      this.dateTime.applyAllDayDefault();
    }
    if (this.allDay) return;
    const duration = projectDurationDefaultForSelection({
      mode: this.options.mode(),
      allDay: this.allDay,
      activeEdit,
      defaultEventTimeMode: defaults.defaultEventTimeMode,
      defaultEventDurationMinutes: defaults.defaultEventDurationMinutes,
    });
    if (duration !== null) this.addDuration(duration);
    const idleTimeoutMinutes = projectDefaultIdleTimeoutMinutes(defaults, this.globalFocusIdleDefaults());
    this.applyPomodoroConfigDraft(projectDefaultPomodoroConfig(defaults, idleTimeoutMinutes), false);
    this.idleTimeoutEnabled = idleTimeoutMinutes !== null;
    this.idleTimeoutMinutesDraft = idleTimeoutMinutes ?? this.options.preferences().idleThresholdMinutes;
  }

  currentPayloadInput(): EventPanelPayloadInput {
    return {
      title: this.title,
      startDate: this.startDate,
      startTime: this.startTime,
      endDate: this.endDate,
      endTime: this.endTime,
      color: this.color,
      ...eventPlaceIds(this.place),
      linkedTaskIds: [],
      environmentId: this.environmentId,
      playlistId: this.playlistId,
      musicOutputDevice: this.musicOutputDevice,
      description: this.description,
      recurrence: this.recurrence,
      notifications: collectEventPanelNotifications({
        enabled: this.notificationsEnabled,
        selected: this.selectedNotificationMinutes,
        custom: this.customNotifications,
      }),
      pomodoroConfig: buildEventPanelPomodoroConfig({
        allDay: this.allDay,
        enabled: this.pomodoroEnabled,
        preset: this.pomodoroPreset,
        customRhythmMode: this.customRhythmMode,
        sequenceSteps: this.sequenceSteps,
        focusDurationMinutes: this.focusDurationMinutes,
        shortBreakMinutes: this.shortBreakMinutes,
        longBreakMinutes: this.longBreakMinutes,
        longBreakAfterFocusCount: this.longBreakAfterFocusCount,
        idleTimeoutMinutes: this.idleTimeoutMinutesForPayload,
      }),
      allDay: this.allDay,
      meetingEnabled: this.meetingEnabled,
      location: this.location,
      eventUrl: this.eventUrl,
      transparency: this.transparency,
      eventStatus: this.eventStatus,
      visibility: this.visibility,
      attendees: this.attendees,
      localParticipationStatus: this.localParticipationStatus,
      guestCanModify: this.guestCanModify,
      guestCanInviteOthers: this.guestCanInviteOthers,
      guestCanSeeOtherGuests: this.guestCanSeeOtherGuests,
    };
  }

  changesPayload(): Partial<CalendarEvent> {
    return buildEventPanelChangesPayload(this.currentPayloadInput());
  }

  /** Restored text was uneditable until now, so it joins the baseline with the heavy fields. */
  heavyPayload(): Partial<CalendarEvent> {
    const changes = this.changesPayload();
    return {
      ...buildEventPanelHeavyInitPayload(this.currentPayloadInput()),
      ...(this.titleRestored ? { title: changes.title } : {}),
      ...(this.locationRestored ? { location: changes.location } : {}),
    };
  }

  saveData(): PanelSaveData {
    return buildEventPanelSaveData(this.currentPayloadInput());
  }

  emitChange(): void {
    if (this.startDate && this.startTime && this.endTime
      && this.endDate === this.startDate && this.endTime < this.startTime) {
      this.dateTime.syncEndDateFromTimes();
    }
    this.options.onChange()?.(this.changesPayload());
  }

  private assignTimes(start: string, end: string): void {
    this.startDate = start.split(" ")[0] ?? "";
    this.startTime = start.split(" ")[1] ?? "";
    this.endDate = end.split(" ")[0] ?? "";
    this.endTime = end.split(" ")[1] ?? "";
    this.dateTime.syncTimeDrafts();
  }

  private applyNotifications(notifications: number[]): void {
    this.notificationsEnabled = notifications.length > 0;
    this.selectedNotificationMinutes = new Set<number>();
    this.customNotifications = [];
    const presets = new Set([0, 5, 10, 30, 60, 1440]);
    for (const minutes of notifications) {
      if (presets.has(minutes)) {
        this.selectedNotificationMinutes.add(minutes);
        continue;
      }
      const unit = [10080, 1440, 60, 1].find((candidate) => minutes > 0 && minutes % candidate === 0) ?? 1;
      if (this.customNotifications.length < 2) {
        this.customNotifications = [...this.customNotifications, { amount: minutes / unit, unit }];
      }
    }
  }

  private addDuration(minutes: number): void {
    const [year, month, day] = this.startDate.split("-").map(Number);
    const [hour, minute] = this.startTime.split(":").map(Number);
    if (![year, month, day, hour, minute].every(Number.isInteger) || minutes <= 0) return;
    const next = new Date(year, month - 1, day, hour, minute + minutes);
    this.endDate = `${next.getFullYear()}-${String(next.getMonth() + 1).padStart(2, "0")}-${String(next.getDate()).padStart(2, "0")}`;
    this.endTime = `${String(next.getHours()).padStart(2, "0")}:${String(next.getMinutes()).padStart(2, "0")}`;
    this.dateTime.syncTimeDrafts();
  }
}
