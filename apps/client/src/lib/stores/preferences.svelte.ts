import {
  type FontFamilyId,
  FONT_FAMILIES,
  DEFAULT_FONT_FAMILY_ID,
  DEFAULT_FONT_SCALE,
  DEFAULT_CALENDAR_DIM_PAST_EVENTS,
  DEFAULT_PROFILE_DISPLAY_NAME,
  DEFAULT_PROFILE_FULL_NAME,
  DEFAULT_PROFILE_IMAGE,
  DEFAULT_PROFILE_USE_IMAGE,
  DEFAULT_MUSIC_PAUSE_ON_POMODORO_PAUSE,
  DEFAULT_MUSIC_PAUSE_SOUNDSCAPE_WITH_MUSIC,
  DEFAULT_CALENDAR_TIME_FORMAT,
  DEFAULT_FOCUS_ADAPTIVE_PRESET_ENABLED,
  DEFAULT_FOCUS_BLOCK_SYSTEM_SHORTCUTS,
  DEFAULT_FOCUS_IDLE_PAUSE_ON_EVENT_CREATE,
  DEFAULT_FOCUS_IDLE_THRESHOLD_MINUTES,
  DEFAULT_FOCUS_BREAK_END_WARNING_SECONDS,
  DEFAULT_FOCUS_BREAK_END_ESC_PRESSES,
  DEFAULT_FOCUS_BREAK_EXTENSION_LIMIT,
  DEFAULT_FOCUS_BREAK_FINISHED_REPEAT_SECONDS,
  DEFAULT_FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES,
  DEFAULT_NOTES_MENTION_NOTIFICATIONS_ENABLED,
  DEFAULT_NOTES_NOTIFICATION_INCLUDE_CONTENT,
  DEFAULT_SYNC_NOTIFICATIONS_ENABLED,
  DEFAULT_COLLABORATION_INVITATION_NOTIFICATIONS_ENABLED,
  DEFAULT_COLLABORATION_NOTIFICATION_INCLUDE_CONTENT,
  DEFAULT_NOTES_REMINDER_NOTIFICATIONS_ENABLED,
  DEFAULT_NOTES_TASK_MENTION_NOTIFICATIONS_ENABLED,
  DEFAULT_NOTES_USER_MENTION_NOTIFICATIONS_ENABLED,
  DEFAULT_NOTES_SHOW_PROPERTY_ICONS,
  DEFAULT_PROJECTS_SHOW_PROPERTY_ICONS,
  DEFAULT_TITLE_BAR_VISIBILITY,
  DEFAULT_CALENDAR_VIEW_MODE,
  DEFAULT_CONTACT_TRUST_DURATION,
  LANGUAGE_PREFERENCES,
  type CalendarTimeFormat,
  type CalendarViewMode,
  type FocusBreakEndEscPresses,
  type FocusBreakExtensionLimit,
  type FocusBreakSoundIntervalSeconds,
  type FocusPauseNotificationIntervalMinutes,
  type LanguagePreference,
  type ContactTrustDuration,
  type TitleBarControlId,
  type TitleBarIconId,
  type TitleBarVisibility,
  clampFocusIdleThresholdMinutes,
  clampFontScale,
  getFontFamilyById,
  isCalendarTimeFormat,
  isCalendarViewMode,
  isContactTrustDuration,
  isProfileColor,
  randomProfileColor,
  isProfileImage,
  type ProfileImage,
  isTitleBarControlId,
  parseFocusBreakEndEscPresses,
  parseFocusBreakExtensionLimit,
  parseFocusBreakSoundIntervalSeconds,
  parseFocusPauseNotificationIntervalMinutes,
  parseTitleBarOrder,
  parseTitleBarVisibility,
  normalizeProfileDisplayName,
  normalizeProfileFullName,
  resolveFontFamilyStack,
} from "./preference-options";
import { configKeyChanged, getConfigKey, onConfigChangedElsewhere, setConfigKey } from "../vault/config";
import { FALLBACK_COLOR_INDEX, type EventColor } from "$lib/calendar/types";
import { QUICK_NOTE_BACKGROUNDS, type QuickNoteBackground } from "$lib/quick-notes/types";
import {
  isDefaultProfileImageCrop,
  isProfileImageCrop,
  PROFILE_IMAGE_DEFAULT_CROP,
  type ProfileImageCrop,
} from "$lib/profile/identity";
import { getLocalization } from "$lib/i18n/translator.svelte";
import {
  DEFAULT_NOTES_PAGE_OPEN_MODE,
  isNotesPageOpenMode,
  type NotesPageOpenMode,
} from "$lib/notes/pages/open-mode";
import {
  DEFAULT_SIDEBAR_SORT_ORDER,
  isSidebarSortOrder,
  type SidebarSortOrder,
} from "$lib/utils/sidebar-order";

const PROFILE_DISPLAY_NAME_CONFIG_KEY = "profile.displayName";
const PROFILE_FULL_NAME_CONFIG_KEY = "profile.fullName";
const PROFILE_IMAGE_CONFIG_KEY = "profile.image";
const PROFILE_USE_IMAGE_CONFIG_KEY = "profile.useImage";
const PROFILE_COLOR_CONFIG_KEY = "profile.color";
const PROFILE_IMAGE_CROP_CONFIG_KEY = "profile.imageCrop";
const FONT_FAMILY_CONFIG_KEY = "preferences.fontFamilyId";
const FONT_SCALE_CONFIG_KEY = "preferences.fontScale";
const EVENT_TIMEZONE_DISPLAY_CONFIG_KEY = "preferences.eventTimezoneDisplay";
const CALENDAR_TIME_FORMAT_CONFIG_KEY = "preferences.calendarTimeFormat";
const CALENDAR_VIEW_MODE_CONFIG_KEY = "preferences.calendarViewMode";
const CALENDAR_DIM_PAST_EVENTS_CONFIG_KEY = "preferences.calendarDimPastEvents";
const FOCUS_IDLE_THRESHOLD_MINUTES_CONFIG_KEY = "preferences.focusIdleThresholdMinutes";
const FOCUS_IDLE_PAUSE_ON_EVENT_CREATE_CONFIG_KEY = "preferences.focusIdlePauseOnEventCreate";
const FOCUS_ADAPTIVE_PRESET_ENABLED_CONFIG_KEY = "preferences.focusAdaptivePresetEnabled";
const FOCUS_BREAK_FINISHED_REPEAT_SECONDS_CONFIG_KEY =
  "preferences.focusBreakFinishedRepeatSeconds";
const FOCUS_BREAK_END_WARNING_SECONDS_CONFIG_KEY =
  "preferences.focusBreakEndWarningSeconds";
const FOCUS_BREAK_END_ESC_PRESSES_CONFIG_KEY =
  "preferences.focusBreakEndEscPresses";
const FOCUS_BREAK_EXTENSION_LIMIT_CONFIG_KEY =
  "preferences.focusBreakExtensionLimit";
const FOCUS_BLOCK_SYSTEM_SHORTCUTS_CONFIG_KEY = "preferences.focusBlockSystemShortcuts";
const FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES_CONFIG_KEY =
  "preferences.focusPauseNotificationIntervalMinutes";
const MUSIC_PAUSE_ON_POMODORO_PAUSE_CONFIG_KEY = "preferences.musicPauseOnPomodoroPause";
const MUSIC_PAUSE_SOUNDSCAPE_WITH_MUSIC_CONFIG_KEY = "preferences.musicPauseSoundscapeWithMusic";
const QUICK_NOTES_DEFAULT_COLOR_CONFIG_KEY = "preferences.quickNotesDefaultColor";
const QUICK_NOTES_DEFAULT_BACKGROUND_CONFIG_KEY = "preferences.quickNotesDefaultBackground";
const NOTES_DEFAULT_OPEN_MODE_CONFIG_KEY = "preferences.notesDefaultOpenMode";
const NOTES_SIDEBAR_ORDER_CONFIG_KEY = "preferences.notesSidebarOrder";
const PROJECTS_SIDEBAR_ORDER_CONFIG_KEY = "preferences.projectsSidebarOrder";
const CHAT_SIDEBAR_ORDER_CONFIG_KEY = "preferences.chatSidebarOrder";
const NOTES_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY =
  "preferences.notesMentionNotificationsEnabled";
const NOTES_REMINDER_NOTIFICATIONS_ENABLED_CONFIG_KEY =
  "preferences.notesReminderNotificationsEnabled";
const NOTES_USER_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY =
  "preferences.notesUserMentionNotificationsEnabled";
const NOTES_TASK_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY =
  "preferences.notesTaskMentionNotificationsEnabled";
const NOTES_NOTIFICATION_INCLUDE_CONTENT_CONFIG_KEY =
  "preferences.notesNotificationIncludeContent";
const SYNC_NOTIFICATIONS_ENABLED_CONFIG_KEY = "preferences.syncNotificationsEnabled";
const COLLABORATION_INVITATION_NOTIFICATIONS_ENABLED_CONFIG_KEY =
  "preferences.collaborationInvitationNotificationsEnabled";
const COLLABORATION_NOTIFICATION_INCLUDE_CONTENT_CONFIG_KEY =
  "preferences.collaborationNotificationIncludeContent";
const NOTES_SHOW_PROPERTY_ICONS_CONFIG_KEY = "preferences.notesShowPropertyIcons";
const PROJECTS_SHOW_PROPERTY_ICONS_CONFIG_KEY = "preferences.projectsShowPropertyIcons";
const TITLE_BAR_VISIBILITY_CONFIG_KEY = "preferences.titleBarVisibility";
const TITLE_BAR_ORDER_CONFIG_KEY = "preferences.titleBarOrder";
const CONTACTS_INVITE_TRUST_DEFAULT_CONFIG_KEY = "contacts.trustDefaults.invite";
const CONTACTS_MESSAGE_TRUST_DEFAULT_CONFIG_KEY = "contacts.trustDefaults.message";

export type EventTimezoneDisplay = "device" | "homeZone";
const DEFAULT_EVENT_TIMEZONE_DISPLAY: EventTimezoneDisplay = "device";

function loadSavedFontFamilyId(): FontFamilyId {
  const saved = getConfigKey<string | undefined>(FONT_FAMILY_CONFIG_KEY, undefined);
  if (saved && getFontFamilyById(saved)) return saved;
  return DEFAULT_FONT_FAMILY_ID;
}

function loadSavedFontScale(): number {
  const saved = getConfigKey<number | undefined>(FONT_SCALE_CONFIG_KEY, undefined);
  if (typeof saved !== "number" || !Number.isFinite(saved)) return DEFAULT_FONT_SCALE;
  return clampFontScale(saved);
}

function loadSavedEventTimezoneDisplay(): EventTimezoneDisplay {
  const saved = getConfigKey<string | undefined>(EVENT_TIMEZONE_DISPLAY_CONFIG_KEY, undefined);
  if (saved === "device" || saved === "homeZone") return saved;
  return DEFAULT_EVENT_TIMEZONE_DISPLAY;
}

function loadSavedProfileDisplayName(): string {
  const saved = getConfigKey<unknown>(PROFILE_DISPLAY_NAME_CONFIG_KEY, undefined);
  if (typeof saved !== "string") return DEFAULT_PROFILE_DISPLAY_NAME;
  const normalized = normalizeProfileDisplayName(saved);
  return normalized.ok ? normalized.value : DEFAULT_PROFILE_DISPLAY_NAME;
}

function loadSavedProfileFullName(): string {
  const saved = getConfigKey<unknown>(PROFILE_FULL_NAME_CONFIG_KEY, undefined);
  if (typeof saved !== "string") return DEFAULT_PROFILE_FULL_NAME;
  const normalized = normalizeProfileFullName(saved);
  return normalized.ok ? normalized.value : DEFAULT_PROFILE_FULL_NAME;
}

function loadSavedProfileImage(): ProfileImage | null {
  const saved = getConfigKey<unknown>(PROFILE_IMAGE_CONFIG_KEY, undefined);
  return isProfileImage(saved) ? { path: saved.path, byteSize: saved.byteSize } : DEFAULT_PROFILE_IMAGE;
}

function loadSavedProfileUseImage(): boolean {
  const saved = getConfigKey<unknown>(PROFILE_USE_IMAGE_CONFIG_KEY, undefined);
  return typeof saved === "boolean" ? saved : DEFAULT_PROFILE_USE_IMAGE;
}

/** Loads the profile color, choosing and saving a random palette slot the first time. */
function loadSavedProfileColor(): EventColor {
  const saved = getConfigKey<unknown>(PROFILE_COLOR_CONFIG_KEY, undefined);
  if (isProfileColor(saved)) return saved;
  const color = randomProfileColor();
  setConfigKey(PROFILE_COLOR_CONFIG_KEY, color);
  return color;
}

function loadSavedProfileImageCrop(): ProfileImageCrop {
  const saved = getConfigKey<unknown>(PROFILE_IMAGE_CROP_CONFIG_KEY, undefined);
  return isProfileImageCrop(saved) ? { x: saved.x, y: saved.y, zoom: saved.zoom } : { ...PROFILE_IMAGE_DEFAULT_CROP };
}

function loadSavedCalendarTimeFormat(): CalendarTimeFormat {
  const saved = getConfigKey<unknown>(CALENDAR_TIME_FORMAT_CONFIG_KEY, undefined);
  if (isCalendarTimeFormat(saved)) return saved;
  return DEFAULT_CALENDAR_TIME_FORMAT;
}

function loadSavedCalendarViewMode(): CalendarViewMode {
  const saved = getConfigKey<unknown>(CALENDAR_VIEW_MODE_CONFIG_KEY, undefined);
  if (isCalendarViewMode(saved)) return saved;
  return DEFAULT_CALENDAR_VIEW_MODE;
}

function loadSavedCalendarDimPastEvents(): boolean {
  const saved = getConfigKey<unknown>(CALENDAR_DIM_PAST_EVENTS_CONFIG_KEY, undefined);
  if (typeof saved === "boolean") return saved;
  return DEFAULT_CALENDAR_DIM_PAST_EVENTS;
}

function loadSavedFocusIdleThresholdMinutes(): number {
  const saved = getConfigKey<unknown>(FOCUS_IDLE_THRESHOLD_MINUTES_CONFIG_KEY, undefined);
  if (typeof saved === "number") return clampFocusIdleThresholdMinutes(saved);
  return DEFAULT_FOCUS_IDLE_THRESHOLD_MINUTES;
}

function loadSavedFocusIdlePauseOnEventCreate(): boolean {
  const saved = getConfigKey<unknown>(FOCUS_IDLE_PAUSE_ON_EVENT_CREATE_CONFIG_KEY, undefined);
  if (typeof saved === "boolean") return saved;
  return DEFAULT_FOCUS_IDLE_PAUSE_ON_EVENT_CREATE;
}

function loadSavedFocusAdaptivePresetEnabled(): boolean {
  const saved = getConfigKey<unknown>(FOCUS_ADAPTIVE_PRESET_ENABLED_CONFIG_KEY, undefined);
  if (typeof saved === "boolean") return saved;
  return DEFAULT_FOCUS_ADAPTIVE_PRESET_ENABLED;
}

function loadSavedFocusBlockSystemShortcuts(): boolean {
  const saved = getConfigKey<unknown>(FOCUS_BLOCK_SYSTEM_SHORTCUTS_CONFIG_KEY, undefined);
  if (typeof saved === "boolean") return saved;
  return DEFAULT_FOCUS_BLOCK_SYSTEM_SHORTCUTS;
}

function loadSavedFocusBreakFinishedRepeatSeconds(): FocusBreakSoundIntervalSeconds {
  const saved = getConfigKey<unknown>(FOCUS_BREAK_FINISHED_REPEAT_SECONDS_CONFIG_KEY, undefined);
  return parseFocusBreakSoundIntervalSeconds(
    saved,
    DEFAULT_FOCUS_BREAK_FINISHED_REPEAT_SECONDS,
  );
}

function loadSavedFocusBreakEndWarningSeconds(): FocusBreakSoundIntervalSeconds {
  const saved = getConfigKey<unknown>(FOCUS_BREAK_END_WARNING_SECONDS_CONFIG_KEY, undefined);
  return parseFocusBreakSoundIntervalSeconds(
    saved,
    DEFAULT_FOCUS_BREAK_END_WARNING_SECONDS,
  );
}

function loadSavedFocusBreakEndEscPresses(): FocusBreakEndEscPresses {
  const saved = getConfigKey<unknown>(FOCUS_BREAK_END_ESC_PRESSES_CONFIG_KEY, undefined);
  return parseFocusBreakEndEscPresses(saved, DEFAULT_FOCUS_BREAK_END_ESC_PRESSES);
}

function loadSavedFocusBreakExtensionLimit(): FocusBreakExtensionLimit {
  const saved = getConfigKey<unknown>(FOCUS_BREAK_EXTENSION_LIMIT_CONFIG_KEY, undefined);
  return parseFocusBreakExtensionLimit(saved, DEFAULT_FOCUS_BREAK_EXTENSION_LIMIT);
}

function loadSavedFocusPauseNotificationIntervalMinutes():
  FocusPauseNotificationIntervalMinutes {
  const saved = getConfigKey<unknown>(
    FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES_CONFIG_KEY,
    undefined,
  );
  return parseFocusPauseNotificationIntervalMinutes(
    saved,
    DEFAULT_FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES,
  );
}

function loadSavedMusicPauseOnPomodoroPause(): boolean {
  const saved = getConfigKey<unknown>(MUSIC_PAUSE_ON_POMODORO_PAUSE_CONFIG_KEY, undefined);
  if (typeof saved === "boolean") return saved;
  return DEFAULT_MUSIC_PAUSE_ON_POMODORO_PAUSE;
}

function loadSavedMusicPauseSoundscapeWithMusic(): boolean {
  const saved = getConfigKey<unknown>(MUSIC_PAUSE_SOUNDSCAPE_WITH_MUSIC_CONFIG_KEY, undefined);
  if (typeof saved === "boolean") return saved;
  return DEFAULT_MUSIC_PAUSE_SOUNDSCAPE_WITH_MUSIC;
}

function loadSavedQuickNotesDefaultColor(): EventColor {
  const saved = getConfigKey<unknown>(QUICK_NOTES_DEFAULT_COLOR_CONFIG_KEY, undefined);
  return isProfileColor(saved) ? saved : FALLBACK_COLOR_INDEX;
}

function loadSavedQuickNotesDefaultBackground(): QuickNoteBackground | null {
  const saved = getConfigKey<unknown>(QUICK_NOTES_DEFAULT_BACKGROUND_CONFIG_KEY, undefined);
  return QUICK_NOTE_BACKGROUNDS.find((design) => design === saved) ?? null;
}

function loadSavedBooleanPreference(key: string, fallback: boolean): boolean {
  const saved = getConfigKey<unknown>(key, undefined);
  if (typeof saved === "boolean") return saved;
  return fallback;
}

function loadSavedSidebarOrder(key: string): SidebarSortOrder {
  const saved = getConfigKey<unknown>(key, undefined);
  return isSidebarSortOrder(saved) ? saved : DEFAULT_SIDEBAR_SORT_ORDER;
}

function loadSavedNotesDefaultOpenMode(): NotesPageOpenMode {
  const saved = getConfigKey<unknown>(NOTES_DEFAULT_OPEN_MODE_CONFIG_KEY, undefined);
  if (isNotesPageOpenMode(saved)) return saved;
  return DEFAULT_NOTES_PAGE_OPEN_MODE;
}

function loadSavedContactTrustDuration(key: string): ContactTrustDuration {
  const saved = getConfigKey<unknown>(key, undefined);
  return isContactTrustDuration(saved) ? saved : DEFAULT_CONTACT_TRUST_DURATION;
}

function loadSavedTitleBarOrder(): TitleBarIconId[] {
  return parseTitleBarOrder(getConfigKey<unknown>(TITLE_BAR_ORDER_CONFIG_KEY, undefined));
}

function loadSavedTitleBarVisibility(): TitleBarVisibility {
  const saved = getConfigKey<unknown>(TITLE_BAR_VISIBILITY_CONFIG_KEY, undefined);
  return parseTitleBarVisibility(saved);
}

let fontFamilyId = $state<FontFamilyId>(loadSavedFontFamilyId());
let fontScale = $state<number>(loadSavedFontScale());
let eventTimezoneDisplay = $state<EventTimezoneDisplay>(loadSavedEventTimezoneDisplay());
let profileDisplayName = $state<string>(loadSavedProfileDisplayName());
let profileFullName = $state<string>(loadSavedProfileFullName());
let profileImage = $state<ProfileImage | null>(loadSavedProfileImage());
let profileUseImage = $state<boolean>(loadSavedProfileUseImage());
let profileColor = $state<EventColor>(loadSavedProfileColor());
let profileImageCrop = $state<ProfileImageCrop>(loadSavedProfileImageCrop());
let calendarTimeFormat = $state<CalendarTimeFormat>(loadSavedCalendarTimeFormat());
let calendarViewMode = $state<CalendarViewMode>(loadSavedCalendarViewMode());
let calendarDimPastEvents = $state<boolean>(loadSavedCalendarDimPastEvents());
let focusIdleThresholdMinutes = $state<number>(loadSavedFocusIdleThresholdMinutes());
let focusIdlePauseOnEventCreate = $state<boolean>(loadSavedFocusIdlePauseOnEventCreate());
let focusAdaptivePresetEnabled = $state<boolean>(loadSavedFocusAdaptivePresetEnabled());
let focusBreakFinishedRepeatSeconds = $state<FocusBreakSoundIntervalSeconds>(
  loadSavedFocusBreakFinishedRepeatSeconds(),
);
let focusBreakEndWarningSeconds = $state<FocusBreakSoundIntervalSeconds>(
  loadSavedFocusBreakEndWarningSeconds(),
);
let focusBreakEndEscPresses = $state<FocusBreakEndEscPresses>(
  loadSavedFocusBreakEndEscPresses(),
);
let focusBreakExtensionLimit = $state<FocusBreakExtensionLimit>(
  loadSavedFocusBreakExtensionLimit(),
);
let focusBlockSystemShortcuts = $state<boolean>(loadSavedFocusBlockSystemShortcuts());
let focusPauseNotificationIntervalMinutes = $state<FocusPauseNotificationIntervalMinutes>(
  loadSavedFocusPauseNotificationIntervalMinutes(),
);
let musicPauseOnPomodoroPause = $state<boolean>(loadSavedMusicPauseOnPomodoroPause());
let musicPauseSoundscapeWithMusic = $state<boolean>(loadSavedMusicPauseSoundscapeWithMusic());
let quickNotesDefaultColor = $state<EventColor>(loadSavedQuickNotesDefaultColor());
let quickNotesDefaultBackground = $state<QuickNoteBackground | null>(loadSavedQuickNotesDefaultBackground());
let notesDefaultOpenMode = $state<NotesPageOpenMode>(loadSavedNotesDefaultOpenMode());
let notesSidebarOrder = $state<SidebarSortOrder>(loadSavedSidebarOrder(NOTES_SIDEBAR_ORDER_CONFIG_KEY));
let projectsSidebarOrder = $state<SidebarSortOrder>(loadSavedSidebarOrder(PROJECTS_SIDEBAR_ORDER_CONFIG_KEY));
let chatSidebarOrder = $state<SidebarSortOrder>(loadSavedSidebarOrder(CHAT_SIDEBAR_ORDER_CONFIG_KEY));
let notesMentionNotificationsEnabled = $state<boolean>(
  loadSavedBooleanPreference(
    NOTES_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_NOTES_MENTION_NOTIFICATIONS_ENABLED,
  ),
);
let notesReminderNotificationsEnabled = $state<boolean>(
  loadSavedBooleanPreference(
    NOTES_REMINDER_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_NOTES_REMINDER_NOTIFICATIONS_ENABLED,
  ),
);
let notesUserMentionNotificationsEnabled = $state<boolean>(
  loadSavedBooleanPreference(
    NOTES_USER_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_NOTES_USER_MENTION_NOTIFICATIONS_ENABLED,
  ),
);
let notesTaskMentionNotificationsEnabled = $state<boolean>(
  loadSavedBooleanPreference(
    NOTES_TASK_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_NOTES_TASK_MENTION_NOTIFICATIONS_ENABLED,
  ),
);
let notesNotificationIncludeContent = $state<boolean>(
  loadSavedBooleanPreference(
    NOTES_NOTIFICATION_INCLUDE_CONTENT_CONFIG_KEY,
    DEFAULT_NOTES_NOTIFICATION_INCLUDE_CONTENT,
  ),
);
let syncNotificationsEnabled = $state<boolean>(
  loadSavedBooleanPreference(SYNC_NOTIFICATIONS_ENABLED_CONFIG_KEY, DEFAULT_SYNC_NOTIFICATIONS_ENABLED),
);
let collaborationInvitationNotificationsEnabled = $state<boolean>(
  loadSavedBooleanPreference(
    COLLABORATION_INVITATION_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_COLLABORATION_INVITATION_NOTIFICATIONS_ENABLED,
  ),
);
let collaborationNotificationIncludeContent = $state<boolean>(
  loadSavedBooleanPreference(
    COLLABORATION_NOTIFICATION_INCLUDE_CONTENT_CONFIG_KEY,
    DEFAULT_COLLABORATION_NOTIFICATION_INCLUDE_CONTENT,
  ),
);
let notesShowPropertyIcons = $state<boolean>(
  loadSavedBooleanPreference(NOTES_SHOW_PROPERTY_ICONS_CONFIG_KEY, DEFAULT_NOTES_SHOW_PROPERTY_ICONS),
);
let projectsShowPropertyIcons = $state<boolean>(
  loadSavedBooleanPreference(PROJECTS_SHOW_PROPERTY_ICONS_CONFIG_KEY, DEFAULT_PROJECTS_SHOW_PROPERTY_ICONS),
);
let titleBarVisibility = $state<TitleBarVisibility>(loadSavedTitleBarVisibility());
let titleBarOrder = $state.raw<readonly TitleBarIconId[]>(loadSavedTitleBarOrder());
let contactsInviteTrustDefault = $state<ContactTrustDuration>(
  loadSavedContactTrustDuration(CONTACTS_INVITE_TRUST_DEFAULT_CONFIG_KEY),
);
let contactsMessageTrustDefault = $state<ContactTrustDuration>(
  loadSavedContactTrustDuration(CONTACTS_MESSAGE_TRUST_DEFAULT_CONFIG_KEY),
);
const localization = getLocalization();

function applyPreferencesToDom(): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  root.style.setProperty("--font-family", resolveFontFamilyStack(fontFamilyId));
  root.style.setProperty("--font-scale", String(fontScale));
}

// Apply initial preferences on module load so first paint matches stored
// values. The CSS fallbacks keep the app readable if this runs late.
if (typeof document !== "undefined") {
  applyPreferencesToDom();
}

/** Config branches this store reads, so a change another window saved under them reloads it. */
const PREFERENCE_CONFIG_BRANCHES = ["preferences", "profile", "contacts.trustDefaults"] as const;

/**
 * Reread every preference from the cache, after another window saved some of them or once a vault opened behind a screen
 * that had already loaded this store.
 */
export function reloadSavedPreferences(): void {
  fontFamilyId = loadSavedFontFamilyId();
  fontScale = loadSavedFontScale();
  eventTimezoneDisplay = loadSavedEventTimezoneDisplay();
  profileDisplayName = loadSavedProfileDisplayName();
  profileFullName = loadSavedProfileFullName();
  profileImage = loadSavedProfileImage();
  profileUseImage = loadSavedProfileUseImage();
  profileColor = loadSavedProfileColor();
  profileImageCrop = loadSavedProfileImageCrop();
  calendarTimeFormat = loadSavedCalendarTimeFormat();
  calendarViewMode = loadSavedCalendarViewMode();
  calendarDimPastEvents = loadSavedCalendarDimPastEvents();
  focusIdleThresholdMinutes = loadSavedFocusIdleThresholdMinutes();
  focusIdlePauseOnEventCreate = loadSavedFocusIdlePauseOnEventCreate();
  focusAdaptivePresetEnabled = loadSavedFocusAdaptivePresetEnabled();
  focusBreakFinishedRepeatSeconds = loadSavedFocusBreakFinishedRepeatSeconds();
  focusBreakEndWarningSeconds = loadSavedFocusBreakEndWarningSeconds();
  focusBreakEndEscPresses = loadSavedFocusBreakEndEscPresses();
  focusBreakExtensionLimit = loadSavedFocusBreakExtensionLimit();
  focusBlockSystemShortcuts = loadSavedFocusBlockSystemShortcuts();
  focusPauseNotificationIntervalMinutes = loadSavedFocusPauseNotificationIntervalMinutes();
  musicPauseOnPomodoroPause = loadSavedMusicPauseOnPomodoroPause();
  musicPauseSoundscapeWithMusic = loadSavedMusicPauseSoundscapeWithMusic();
  quickNotesDefaultColor = loadSavedQuickNotesDefaultColor();
  quickNotesDefaultBackground = loadSavedQuickNotesDefaultBackground();
  notesDefaultOpenMode = loadSavedNotesDefaultOpenMode();
  notesSidebarOrder = loadSavedSidebarOrder(NOTES_SIDEBAR_ORDER_CONFIG_KEY);
  projectsSidebarOrder = loadSavedSidebarOrder(PROJECTS_SIDEBAR_ORDER_CONFIG_KEY);
  chatSidebarOrder = loadSavedSidebarOrder(CHAT_SIDEBAR_ORDER_CONFIG_KEY);
  notesMentionNotificationsEnabled = loadSavedBooleanPreference(
    NOTES_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_NOTES_MENTION_NOTIFICATIONS_ENABLED,
  );
  notesReminderNotificationsEnabled = loadSavedBooleanPreference(
    NOTES_REMINDER_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_NOTES_REMINDER_NOTIFICATIONS_ENABLED,
  );
  notesUserMentionNotificationsEnabled = loadSavedBooleanPreference(
    NOTES_USER_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_NOTES_USER_MENTION_NOTIFICATIONS_ENABLED,
  );
  notesTaskMentionNotificationsEnabled = loadSavedBooleanPreference(
    NOTES_TASK_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_NOTES_TASK_MENTION_NOTIFICATIONS_ENABLED,
  );
  notesNotificationIncludeContent = loadSavedBooleanPreference(
    NOTES_NOTIFICATION_INCLUDE_CONTENT_CONFIG_KEY,
    DEFAULT_NOTES_NOTIFICATION_INCLUDE_CONTENT,
  );
  syncNotificationsEnabled = loadSavedBooleanPreference(
    SYNC_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_SYNC_NOTIFICATIONS_ENABLED,
  );
  collaborationInvitationNotificationsEnabled = loadSavedBooleanPreference(
    COLLABORATION_INVITATION_NOTIFICATIONS_ENABLED_CONFIG_KEY,
    DEFAULT_COLLABORATION_INVITATION_NOTIFICATIONS_ENABLED,
  );
  collaborationNotificationIncludeContent = loadSavedBooleanPreference(
    COLLABORATION_NOTIFICATION_INCLUDE_CONTENT_CONFIG_KEY,
    DEFAULT_COLLABORATION_NOTIFICATION_INCLUDE_CONTENT,
  );
  notesShowPropertyIcons = loadSavedBooleanPreference(NOTES_SHOW_PROPERTY_ICONS_CONFIG_KEY, DEFAULT_NOTES_SHOW_PROPERTY_ICONS);
  projectsShowPropertyIcons = loadSavedBooleanPreference(
    PROJECTS_SHOW_PROPERTY_ICONS_CONFIG_KEY,
    DEFAULT_PROJECTS_SHOW_PROPERTY_ICONS,
  );
  titleBarVisibility = loadSavedTitleBarVisibility();
  titleBarOrder = loadSavedTitleBarOrder();
  contactsInviteTrustDefault = loadSavedContactTrustDuration(CONTACTS_INVITE_TRUST_DEFAULT_CONFIG_KEY);
  contactsMessageTrustDefault = loadSavedContactTrustDuration(CONTACTS_MESSAGE_TRUST_DEFAULT_CONFIG_KEY);
  applyPreferencesToDom();
}

onConfigChangedElsewhere((keys) => {
  if (PREFERENCE_CONFIG_BRANCHES.some((branch) => configKeyChanged(keys, branch))) reloadSavedPreferences();
});

function setFontFamily(id: FontFamilyId): void {
  if (!getFontFamilyById(id)) return;
  fontFamilyId = id;
  applyPreferencesToDom();
  setConfigKey(FONT_FAMILY_CONFIG_KEY, id);
}

function setFontScale(value: number): void {
  const clamped = clampFontScale(value);
  fontScale = clamped;
  applyPreferencesToDom();
  setConfigKey(FONT_SCALE_CONFIG_KEY, clamped);
}

function setEventTimezoneDisplay(value: EventTimezoneDisplay): void {
  eventTimezoneDisplay = value;
  setConfigKey(EVENT_TIMEZONE_DISPLAY_CONFIG_KEY, value);
}

function setProfileDisplayName(value: string): boolean {
  const normalized = normalizeProfileDisplayName(value);
  if (!normalized.ok) return false;
  profileDisplayName = normalized.value;
  setConfigKey(
    PROFILE_DISPLAY_NAME_CONFIG_KEY,
    normalized.value ? normalized.value : undefined,
  );
  return true;
}

function setProfileFullName(value: string): boolean {
  const normalized = normalizeProfileFullName(value);
  if (!normalized.ok) return false;
  profileFullName = normalized.value;
  setConfigKey(
    PROFILE_FULL_NAME_CONFIG_KEY,
    normalized.value ? normalized.value : undefined,
  );
  return true;
}

/** Set the managed picture and its crop together; removing the picture resets the crop. */
function setProfileImage(
  value: ProfileImage | null,
  crop: ProfileImageCrop = PROFILE_IMAGE_DEFAULT_CROP,
): boolean {
  if (value !== null && !isProfileImage(value)) return false;
  if (!isProfileImageCrop(crop)) return false;
  profileImage = value === null ? null : { path: value.path, byteSize: value.byteSize };
  setConfigKey(PROFILE_IMAGE_CONFIG_KEY, profileImage === null ? undefined : { ...profileImage });
  return setProfileImageCrop(profileImage === null ? PROFILE_IMAGE_DEFAULT_CROP : crop);
}

function setProfileImageCrop(value: ProfileImageCrop): boolean {
  if (!isProfileImageCrop(value)) return false;
  const crop = { x: value.x, y: value.y, zoom: value.zoom };
  profileImageCrop = crop;
  setConfigKey(PROFILE_IMAGE_CROP_CONFIG_KEY, isDefaultProfileImageCrop(crop) ? undefined : { ...crop });
  return true;
}

function setProfileUseImage(value: boolean): void {
  profileUseImage = value;
  setConfigKey(PROFILE_USE_IMAGE_CONFIG_KEY, value === DEFAULT_PROFILE_USE_IMAGE ? undefined : value);
}

function setProfileColor(value: EventColor): boolean {
  if (!isProfileColor(value)) return false;
  profileColor = value;
  setConfigKey(PROFILE_COLOR_CONFIG_KEY, value);
  return true;
}

function setContactsInviteTrustDefault(value: ContactTrustDuration): void {
  if (!isContactTrustDuration(value)) return;
  contactsInviteTrustDefault = value;
  setConfigKey(CONTACTS_INVITE_TRUST_DEFAULT_CONFIG_KEY, value === DEFAULT_CONTACT_TRUST_DURATION ? undefined : value);
}

function setContactsMessageTrustDefault(value: ContactTrustDuration): void {
  if (!isContactTrustDuration(value)) return;
  contactsMessageTrustDefault = value;
  setConfigKey(CONTACTS_MESSAGE_TRUST_DEFAULT_CONFIG_KEY, value === DEFAULT_CONTACT_TRUST_DURATION ? undefined : value);
}

function setCalendarTimeFormat(value: CalendarTimeFormat): void {
  if (!isCalendarTimeFormat(value)) return;
  calendarTimeFormat = value;
  setConfigKey(CALENDAR_TIME_FORMAT_CONFIG_KEY, value);
}

function setCalendarViewMode(value: CalendarViewMode): void {
  if (!isCalendarViewMode(value)) return;
  if (value === calendarViewMode) return;
  calendarViewMode = value;
  setConfigKey(CALENDAR_VIEW_MODE_CONFIG_KEY, value);
}

function setCalendarDimPastEvents(value: boolean): void {
  calendarDimPastEvents = value;
  setConfigKey(CALENDAR_DIM_PAST_EVENTS_CONFIG_KEY, value);
}

function setFocusIdleThresholdMinutes(value: number): void {
  const clamped = clampFocusIdleThresholdMinutes(value);
  focusIdleThresholdMinutes = clamped;
  setConfigKey(FOCUS_IDLE_THRESHOLD_MINUTES_CONFIG_KEY, clamped);
}

function setFocusIdlePauseOnEventCreate(value: boolean): void {
  focusIdlePauseOnEventCreate = value;
  setConfigKey(FOCUS_IDLE_PAUSE_ON_EVENT_CREATE_CONFIG_KEY, value);
}

function setFocusAdaptivePresetEnabled(value: boolean): void {
  focusAdaptivePresetEnabled = value;
  setConfigKey(FOCUS_ADAPTIVE_PRESET_ENABLED_CONFIG_KEY, value);
}

function setFocusBreakFinishedRepeatSeconds(value: number): void {
  const parsed = parseFocusBreakSoundIntervalSeconds(
    value,
    DEFAULT_FOCUS_BREAK_FINISHED_REPEAT_SECONDS,
  );
  focusBreakFinishedRepeatSeconds = parsed;
  setConfigKey(FOCUS_BREAK_FINISHED_REPEAT_SECONDS_CONFIG_KEY, parsed);
}

function setFocusBreakEndWarningSeconds(value: number): void {
  const parsed = parseFocusBreakSoundIntervalSeconds(
    value,
    DEFAULT_FOCUS_BREAK_END_WARNING_SECONDS,
  );
  focusBreakEndWarningSeconds = parsed;
  setConfigKey(FOCUS_BREAK_END_WARNING_SECONDS_CONFIG_KEY, parsed);
}

function setFocusBreakEndEscPresses(value: number | null): void {
  const parsed = parseFocusBreakEndEscPresses(
    value,
    DEFAULT_FOCUS_BREAK_END_ESC_PRESSES,
  );
  focusBreakEndEscPresses = parsed;
  setConfigKey(FOCUS_BREAK_END_ESC_PRESSES_CONFIG_KEY, parsed);
}

function setFocusBreakExtensionLimit(value: number | null): void {
  const parsed = parseFocusBreakExtensionLimit(
    value,
    DEFAULT_FOCUS_BREAK_EXTENSION_LIMIT,
  );
  focusBreakExtensionLimit = parsed;
  setConfigKey(FOCUS_BREAK_EXTENSION_LIMIT_CONFIG_KEY, parsed);
}

function setFocusBlockSystemShortcuts(value: boolean): void {
  focusBlockSystemShortcuts = value;
  setConfigKey(FOCUS_BLOCK_SYSTEM_SHORTCUTS_CONFIG_KEY, value);
}

function setFocusPauseNotificationIntervalMinutes(value: number): void {
  const parsed = parseFocusPauseNotificationIntervalMinutes(
    value,
    DEFAULT_FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES,
  );
  focusPauseNotificationIntervalMinutes = parsed;
  setConfigKey(FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES_CONFIG_KEY, parsed);
}

function setMusicPauseOnPomodoroPause(value: boolean): void {
  musicPauseOnPomodoroPause = value;
  setConfigKey(MUSIC_PAUSE_ON_POMODORO_PAUSE_CONFIG_KEY, value);
}

function setMusicPauseSoundscapeWithMusic(value: boolean): void {
  musicPauseSoundscapeWithMusic = value;
  setConfigKey(MUSIC_PAUSE_SOUNDSCAPE_WITH_MUSIC_CONFIG_KEY, value);
}

function setQuickNotesDefaultColor(value: EventColor): void {
  if (!isProfileColor(value)) return;
  quickNotesDefaultColor = value;
  setConfigKey(QUICK_NOTES_DEFAULT_COLOR_CONFIG_KEY, value === FALLBACK_COLOR_INDEX ? undefined : value);
}

function setQuickNotesDefaultBackground(value: QuickNoteBackground | null): void {
  if (value !== null && !QUICK_NOTE_BACKGROUNDS.includes(value)) return;
  quickNotesDefaultBackground = value;
  setConfigKey(QUICK_NOTES_DEFAULT_BACKGROUND_CONFIG_KEY, value ?? undefined);
}

function setNotesDefaultOpenMode(value: NotesPageOpenMode): void {
  if (!isNotesPageOpenMode(value)) return;
  notesDefaultOpenMode = value;
  setConfigKey(NOTES_DEFAULT_OPEN_MODE_CONFIG_KEY, value);
}

function setNotesSidebarOrder(value: SidebarSortOrder): void {
  if (!isSidebarSortOrder(value)) return;
  notesSidebarOrder = value;
  setConfigKey(NOTES_SIDEBAR_ORDER_CONFIG_KEY, value);
}

function setProjectsSidebarOrder(value: SidebarSortOrder): void {
  if (!isSidebarSortOrder(value)) return;
  projectsSidebarOrder = value;
  setConfigKey(PROJECTS_SIDEBAR_ORDER_CONFIG_KEY, value);
}

function setChatSidebarOrder(value: SidebarSortOrder): void {
  if (!isSidebarSortOrder(value)) return;
  chatSidebarOrder = value;
  setConfigKey(CHAT_SIDEBAR_ORDER_CONFIG_KEY, value);
}

function setNotesMentionNotificationsEnabled(value: boolean): void {
  notesMentionNotificationsEnabled = value;
  setConfigKey(NOTES_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY, value);
}

function setNotesReminderNotificationsEnabled(value: boolean): void {
  notesReminderNotificationsEnabled = value;
  setConfigKey(NOTES_REMINDER_NOTIFICATIONS_ENABLED_CONFIG_KEY, value);
}

function setNotesUserMentionNotificationsEnabled(value: boolean): void {
  notesUserMentionNotificationsEnabled = value;
  setConfigKey(NOTES_USER_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY, value);
}

function setNotesTaskMentionNotificationsEnabled(value: boolean): void {
  notesTaskMentionNotificationsEnabled = value;
  setConfigKey(NOTES_TASK_MENTION_NOTIFICATIONS_ENABLED_CONFIG_KEY, value);
}

function setNotesNotificationIncludeContent(value: boolean): void {
  notesNotificationIncludeContent = value;
  setConfigKey(NOTES_NOTIFICATION_INCLUDE_CONTENT_CONFIG_KEY, value);
}

function setSyncNotificationsEnabled(value: boolean): void {
  syncNotificationsEnabled = value;
  setConfigKey(SYNC_NOTIFICATIONS_ENABLED_CONFIG_KEY, value);
}

function setCollaborationInvitationNotificationsEnabled(value: boolean): void {
  collaborationInvitationNotificationsEnabled = value;
  setConfigKey(COLLABORATION_INVITATION_NOTIFICATIONS_ENABLED_CONFIG_KEY, value);
}

function setCollaborationNotificationIncludeContent(value: boolean): void {
  collaborationNotificationIncludeContent = value;
  setConfigKey(COLLABORATION_NOTIFICATION_INCLUDE_CONTENT_CONFIG_KEY, value);
}

function setNotesShowPropertyIcons(value: boolean): void {
  notesShowPropertyIcons = value;
  setConfigKey(NOTES_SHOW_PROPERTY_ICONS_CONFIG_KEY, value);
}

function setProjectsShowPropertyIcons(value: boolean): void {
  projectsShowPropertyIcons = value;
  setConfigKey(PROJECTS_SHOW_PROPERTY_ICONS_CONFIG_KEY, value);
}

function setTitleBarControlVisible(id: TitleBarControlId, visible: boolean): void {
  if (!isTitleBarControlId(id)) return;
  titleBarVisibility = { ...titleBarVisibility, [id]: visible };
  setConfigKey(TITLE_BAR_VISIBILITY_CONFIG_KEY, titleBarVisibility);
}

function toggleTitleBarControl(id: TitleBarControlId): void {
  setTitleBarControlVisible(id, !titleBarVisibility[id]);
}

/** Reorder the title bar icons, keeping every icon exactly once. */
function setTitleBarOrder(order: readonly string[]): void {
  titleBarOrder = parseTitleBarOrder(order);
  setConfigKey(TITLE_BAR_ORDER_CONFIG_KEY, [...titleBarOrder]);
}

function resetTitleBarVisibility(): void {
  titleBarVisibility = { ...DEFAULT_TITLE_BAR_VISIBILITY };
  setConfigKey(TITLE_BAR_VISIBILITY_CONFIG_KEY, titleBarVisibility);
}

/**
 * Access app-wide user preferences. Returns getters so Svelte's reactivity
 * picks up changes in consuming components.
 */
export function getPreferences() {
  return {
    get fontFamilyId(): FontFamilyId {
      return fontFamilyId;
    },
    get fontScale(): number {
      return fontScale;
    },
    /** List of curated font family options for building a picker. */
    get fontFamilies(): readonly (typeof FONT_FAMILIES)[number][] {
      return FONT_FAMILIES;
    },
    get eventTimezoneDisplay(): EventTimezoneDisplay {
      return eventTimezoneDisplay;
    },
    get profileDisplayName(): string {
      return profileDisplayName;
    },
    get profileFullName(): string {
      return profileFullName;
    },
    /** Saved profile picture, or null when there is none. */
    get profileImage(): ProfileImage | null {
      return profileImage;
    },
    get profileImagePath(): string | null {
      return profileImage?.path ?? null;
    },
    get profileUseImage(): boolean {
      return profileUseImage;
    },
    /** Picture the avatar shows, or null when there is none or the person turned it off. */
    get profileAvatarImagePath(): string | null {
      return profileUseImage ? profileImage?.path ?? null : null;
    },
    /** Theme palette slot behind the avatar initials. */
    get profileColor(): EventColor {
      return profileColor;
    },
    /** Square crop applied to the profile picture wherever the avatar renders. */
    get profileImageCrop(): ProfileImageCrop {
      return profileImageCrop;
    },
    get languagePreference(): LanguagePreference {
      return localization.languagePreference;
    },
    get languagePreferences(): readonly (typeof LANGUAGE_PREFERENCES)[number][] {
      return LANGUAGE_PREFERENCES;
    },
    get calendarTimeFormat(): CalendarTimeFormat {
      return calendarTimeFormat;
    },
    get calendarViewMode(): CalendarViewMode {
      return calendarViewMode;
    },
    get calendarDimPastEvents(): boolean {
      return calendarDimPastEvents;
    },
    get focusIdleThresholdMinutes(): number {
      return focusIdleThresholdMinutes;
    },
    get focusIdlePauseOnEventCreate(): boolean {
      return focusIdlePauseOnEventCreate;
    },
    /** Whether pickers offer the experimental Adaptive preset. */
    get focusAdaptivePresetEnabled(): boolean {
      return focusAdaptivePresetEnabled;
    },
    get focusBreakFinishedRepeatSeconds(): FocusBreakSoundIntervalSeconds {
      return focusBreakFinishedRepeatSeconds;
    },
    get focusBreakEndWarningSeconds(): FocusBreakSoundIntervalSeconds {
      return focusBreakEndWarningSeconds;
    },
    get focusBreakEndEscPresses(): FocusBreakEndEscPresses {
      return focusBreakEndEscPresses;
    },
    get focusBreakExtensionLimit(): FocusBreakExtensionLimit {
      return focusBreakExtensionLimit;
    },
    /** Whether desktop Focus overlays block system shortcuts that would leave them. */
    get focusBlockSystemShortcuts(): boolean {
      return focusBlockSystemShortcuts;
    },
    get focusPauseNotificationIntervalMinutes(): FocusPauseNotificationIntervalMinutes {
      return focusPauseNotificationIntervalMinutes;
    },
    get musicPauseOnPomodoroPause(): boolean {
      return musicPauseOnPomodoroPause;
    },
    /** Whether pausing Music pauses a playing soundscape, which then resumes with Music. */
    get musicPauseSoundscapeWithMusic(): boolean {
      return musicPauseSoundscapeWithMusic;
    },
    /** Palette slot new untagged quick notes start with; existing notes keep theirs when it changes. */
    get quickNotesDefaultColor(): EventColor {
      return quickNotesDefaultColor;
    },
    /** Design new untagged quick notes start with, or null for none; existing notes keep theirs when it changes. */
    get quickNotesDefaultBackground(): QuickNoteBackground | null {
      return quickNotesDefaultBackground;
    },
    get notesDefaultOpenMode(): NotesPageOpenMode {
      return notesDefaultOpenMode;
    },
    get notesSidebarOrder(): SidebarSortOrder {
      return notesSidebarOrder;
    },
    /** Order of groups and projects in the Projects sidebar and project pickers, with starred projects first. */
    get projectsSidebarOrder(): SidebarSortOrder {
      return projectsSidebarOrder;
    },
    /** Default order of Chat sections and channels, which a project can override. */
    get chatSidebarOrder(): SidebarSortOrder {
      return chatSidebarOrder;
    },
    get notesMentionNotificationsEnabled(): boolean {
      return notesMentionNotificationsEnabled;
    },
    get notesReminderNotificationsEnabled(): boolean {
      return notesReminderNotificationsEnabled;
    },
    get notesUserMentionNotificationsEnabled(): boolean {
      return notesUserMentionNotificationsEnabled;
    },
    get notesTaskMentionNotificationsEnabled(): boolean {
      return notesTaskMentionNotificationsEnabled;
    },
    get notesNotificationIncludeContent(): boolean {
      return notesNotificationIncludeContent;
    },
    /** Whether sync, recovery, and backup rows show a desktop notification on this device. */
    get syncNotificationsEnabled(): boolean {
      return syncNotificationsEnabled;
    },
    /** Whether a received invitation shows a desktop notification; shared by every enrolled device. */
    get collaborationInvitationNotificationsEnabled(): boolean {
      return collaborationInvitationNotificationsEnabled;
    },
    /** Whether invitation notifications on this device name the sender and the shared item. */
    get collaborationNotificationIncludeContent(): boolean {
      return collaborationNotificationIncludeContent;
    },
    /** Whether Notes database column headers show their property type icon. */
    get notesShowPropertyIcons(): boolean {
      return notesShowPropertyIcons;
    },
    /** Whether Projects List column headers show their property type icon. */
    get projectsShowPropertyIcons(): boolean {
      return projectsShowPropertyIcons;
    },
    /** Every title bar icon in the order it shows, hidden ones included. */
    get titleBarOrder(): readonly TitleBarIconId[] {
      return titleBarOrder;
    },
    get titleBarVisibility(): TitleBarVisibility {
      return titleBarVisibility;
    },
    /** Trust scope every new contact starts with for inviting the local person. */
    get contactsInviteTrustDefault(): ContactTrustDuration {
      return contactsInviteTrustDefault;
    },
    /** Trust scope every new contact starts with for messaging the local person directly. */
    get contactsMessageTrustDefault(): ContactTrustDuration {
      return contactsMessageTrustDefault;
    },
    setFontFamily,
    setFontScale,
    setProfileDisplayName,
    setProfileFullName,
    setProfileImage,
    setProfileUseImage,
    setProfileColor,
    setProfileImageCrop,
    setLanguagePreference: localization.setLanguagePreference,
    setEventTimezoneDisplay,
    setCalendarTimeFormat,
    setCalendarViewMode,
    setCalendarDimPastEvents,
    setFocusIdleThresholdMinutes,
    setFocusIdlePauseOnEventCreate,
    setFocusAdaptivePresetEnabled,
    setFocusBreakFinishedRepeatSeconds,
    setFocusBreakEndWarningSeconds,
    setFocusBreakEndEscPresses,
    setFocusBreakExtensionLimit,
    setFocusBlockSystemShortcuts,
    setFocusPauseNotificationIntervalMinutes,
    setMusicPauseOnPomodoroPause,
    setMusicPauseSoundscapeWithMusic,
    setQuickNotesDefaultColor,
    setQuickNotesDefaultBackground,
    setNotesDefaultOpenMode,
    setNotesSidebarOrder,
    setProjectsSidebarOrder,
    setChatSidebarOrder,
    setNotesMentionNotificationsEnabled,
    setNotesReminderNotificationsEnabled,
    setNotesUserMentionNotificationsEnabled,
    setNotesTaskMentionNotificationsEnabled,
    setNotesNotificationIncludeContent,
    setSyncNotificationsEnabled,
    setCollaborationInvitationNotificationsEnabled,
    setCollaborationNotificationIncludeContent,
    setNotesShowPropertyIcons,
    setProjectsShowPropertyIcons,
    setTitleBarControlVisible,
    toggleTitleBarControl,
    setTitleBarOrder,
    setContactsInviteTrustDefault,
    setContactsMessageTrustDefault,
    resetFontFamily() {
      setFontFamily(DEFAULT_FONT_FAMILY_ID);
    },
    resetFontScale() {
      setFontScale(DEFAULT_FONT_SCALE);
    },
    resetEventTimezoneDisplay() {
      setEventTimezoneDisplay(DEFAULT_EVENT_TIMEZONE_DISPLAY);
    },
    resetCalendarTimeFormat() {
      setCalendarTimeFormat(DEFAULT_CALENDAR_TIME_FORMAT);
    },
    resetCalendarViewMode() {
      setCalendarViewMode(DEFAULT_CALENDAR_VIEW_MODE);
    },
    resetCalendarDimPastEvents() {
      setCalendarDimPastEvents(DEFAULT_CALENDAR_DIM_PAST_EVENTS);
    },
    resetFocusIdleThresholdMinutes() {
      setFocusIdleThresholdMinutes(DEFAULT_FOCUS_IDLE_THRESHOLD_MINUTES);
    },
    resetFocusIdlePauseOnEventCreate() {
      setFocusIdlePauseOnEventCreate(DEFAULT_FOCUS_IDLE_PAUSE_ON_EVENT_CREATE);
    },
    resetFocusAdaptivePresetEnabled() {
      setFocusAdaptivePresetEnabled(DEFAULT_FOCUS_ADAPTIVE_PRESET_ENABLED);
    },
    resetFocusBreakFinishedRepeatSeconds() {
      setFocusBreakFinishedRepeatSeconds(DEFAULT_FOCUS_BREAK_FINISHED_REPEAT_SECONDS);
    },
    resetFocusBreakEndWarningSeconds() {
      setFocusBreakEndWarningSeconds(DEFAULT_FOCUS_BREAK_END_WARNING_SECONDS);
    },
    resetFocusBreakEndEscPresses() {
      setFocusBreakEndEscPresses(DEFAULT_FOCUS_BREAK_END_ESC_PRESSES);
    },
    resetFocusBreakExtensionLimit() {
      setFocusBreakExtensionLimit(DEFAULT_FOCUS_BREAK_EXTENSION_LIMIT);
    },
    resetFocusPauseNotificationIntervalMinutes() {
      setFocusPauseNotificationIntervalMinutes(
        DEFAULT_FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES,
      );
    },
    resetMusicPauseOnPomodoroPause() {
      setMusicPauseOnPomodoroPause(DEFAULT_MUSIC_PAUSE_ON_POMODORO_PAUSE);
    },
    resetMusicPauseSoundscapeWithMusic() {
      setMusicPauseSoundscapeWithMusic(DEFAULT_MUSIC_PAUSE_SOUNDSCAPE_WITH_MUSIC);
    },
    resetNotesDefaultOpenMode() {
      setNotesDefaultOpenMode(DEFAULT_NOTES_PAGE_OPEN_MODE);
    },
    resetNotesSidebarOrder() {
      setNotesSidebarOrder(DEFAULT_SIDEBAR_SORT_ORDER);
    },
    resetProjectsSidebarOrder() {
      setProjectsSidebarOrder(DEFAULT_SIDEBAR_SORT_ORDER);
    },
    resetChatSidebarOrder() {
      setChatSidebarOrder(DEFAULT_SIDEBAR_SORT_ORDER);
    },
    resetNotesMentionNotificationsEnabled() {
      setNotesMentionNotificationsEnabled(DEFAULT_NOTES_MENTION_NOTIFICATIONS_ENABLED);
    },
    resetNotesReminderNotificationsEnabled() {
      setNotesReminderNotificationsEnabled(DEFAULT_NOTES_REMINDER_NOTIFICATIONS_ENABLED);
    },
    resetNotesUserMentionNotificationsEnabled() {
      setNotesUserMentionNotificationsEnabled(DEFAULT_NOTES_USER_MENTION_NOTIFICATIONS_ENABLED);
    },
    resetNotesTaskMentionNotificationsEnabled() {
      setNotesTaskMentionNotificationsEnabled(DEFAULT_NOTES_TASK_MENTION_NOTIFICATIONS_ENABLED);
    },
    resetNotesNotificationIncludeContent() {
      setNotesNotificationIncludeContent(DEFAULT_NOTES_NOTIFICATION_INCLUDE_CONTENT);
    },
    resetSyncNotificationsEnabled() {
      setSyncNotificationsEnabled(DEFAULT_SYNC_NOTIFICATIONS_ENABLED);
    },
    resetCollaborationInvitationNotificationsEnabled() {
      setCollaborationInvitationNotificationsEnabled(DEFAULT_COLLABORATION_INVITATION_NOTIFICATIONS_ENABLED);
    },
    resetCollaborationNotificationIncludeContent() {
      setCollaborationNotificationIncludeContent(DEFAULT_COLLABORATION_NOTIFICATION_INCLUDE_CONTENT);
    },
    resetNotesShowPropertyIcons() {
      setNotesShowPropertyIcons(DEFAULT_NOTES_SHOW_PROPERTY_ICONS);
    },
    resetProjectsShowPropertyIcons() {
      setProjectsShowPropertyIcons(DEFAULT_PROJECTS_SHOW_PROPERTY_ICONS);
    },
    resetTitleBarVisibility,
  };
}
