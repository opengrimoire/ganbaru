<script lang="ts" module>
  import { WELCOME_MIN_CANVAS_W } from "$lib/vault/welcome-canvas";
  import { calendarZoomGridMinutesForPercent, calendarZoomHourHeightForPercent } from "$lib/calendar/zoom-levels";
  import { BUILD_PLATFORM, BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";

  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";

  /** The Calendar zoom the scene's day is drawn at, zoomed in from the default so the hour long event reads tall. */
  const SCENE_ZOOM_PERCENT = 200;
  const HOUR_PX = calendarZoomHourHeightForPercent(SCENE_ZOOM_PERCENT);
  /** How the event snaps while it is dragged out, in minutes, as the Calendar snaps at the scene's zoom. */
  const CREATE_SNAP_MINUTES = calendarZoomGridMinutesForPercent(SCENE_ZOOM_PERCENT);

  /**
   * Canvas geometry in logical pixels: a width and a height the room chooses between these bounds. A desktop's smallest
   * width keeps the builder's folder tree beside the review, and the smallest height keeps a row of playlist cards in
   * view under the review's player, or a phone's Save and continue under its Add to playlist button.
   */
  const MIN_CANVAS_W = mobileShell ? WELCOME_MIN_CANVAS_W : 640;
  const MAX_CANVAS_W = 920;
  const MIN_CANVAS_H = 470;
  const MAX_CANVAS_H = 650;
  /** The bezel around the canvas, matching the other welcome scenes (`p-1.5`). */
  const BEZEL = 6;

  export const MUSIC_SCENE_MIN_WIDTH = MIN_CANVAS_W + 2 * BEZEL;
  export const MUSIC_SCENE_MAX_WIDTH = MAX_CANVAS_W + 2 * BEZEL;
  export const MUSIC_SCENE_MIN_HEIGHT = MIN_CANVAS_H + 2 * BEZEL;
  export const MUSIC_SCENE_MAX_HEIGHT = MAX_CANVAS_H + 2 * BEZEL;
</script>

<script lang="ts">
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import Music from "@lucide/svelte/icons/eighth-notes";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import ListMusic from "@lucide/svelte/icons/list-music";
  import ListPlus from "@lucide/svelte/icons/list-plus";
  import ListTodo from "@lucide/svelte/icons/list-todo";
  import PauseIcon from "@lucide/svelte/icons/pause";
  import Pencil from "@lucide/svelte/icons/pencil";
  import PlayIcon from "@lucide/svelte/icons/play";
  import Plus from "@lucide/svelte/icons/plus";
  import RadioTower from "@lucide/svelte/icons/radio-tower";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Repeat from "@lucide/svelte/icons/repeat";
  import Scissors from "@lucide/svelte/icons/scissors";
  import Search from "@lucide/svelte/icons/search";
  import Shuffle from "@lucide/svelte/icons/shuffle";
  import SkipBack from "@lucide/svelte/icons/skip-back";
  import SkipForward from "@lucide/svelte/icons/skip-forward";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import Users from "@lucide/svelte/icons/users";
  import X from "@lucide/svelte/icons/x";
  import MusicPlaylistIcon from "$lib/components/music/builder/MusicPlaylistIcon.svelte";
  import {
    MUSIC_MOBILE_ICON_BUTTON,
    MUSIC_MOBILE_ICON_SIZE,
    MUSIC_MOBILE_ICON_STROKE,
  } from "$lib/components/music/mobile/controls";
  import PomodoroProgressRing from "$lib/components/pomodoro/PomodoroProgressRing.svelte";
  import WelcomeCursor from "$lib/components/vault/welcome/WelcomeCursor.svelte";
  import WelcomeDayHeaderLabel from "$lib/components/vault/welcome/WelcomeDayHeaderLabel.svelte";
  import WelcomePhoneBottomBar, {
    WELCOME_PHONE_BOTTOM_BAR_H,
  } from "$lib/components/vault/welcome/WelcomePhoneBottomBar.svelte";
  import WelcomePhoneCalendarCorner from "$lib/components/vault/welcome/WelcomePhoneCalendarCorner.svelte";
  import WelcomePhoneCalendarToolbar, {
    WELCOME_PHONE_CALENDAR_TOOLBAR_H,
  } from "$lib/components/vault/welcome/WelcomePhoneCalendarToolbar.svelte";
  import WelcomeTitleBar, {
    WELCOME_TITLE_BAR_PX,
    WELCOME_TITLE_RING_PROGRESS_CLASS,
    WELCOME_TITLE_RING_SIZE,
    WELCOME_TITLE_RING_TRACK_CLASS,
    type WelcomeTitleTab,
  } from "$lib/components/vault/welcome/WelcomeTitleBar.svelte";
  import WelcomeFilmEventPanel from "$lib/components/vault/welcome/WelcomeFilmEventPanel.svelte";
  import WelcomeFilmNotification, { type FilmNotificationKind } from "$lib/components/vault/welcome/WelcomeFilmNotification.svelte";
  import { CALENDAR_SCROLLBAR_TRACK_PX, calendarScrollbarThumb } from "$lib/calendar/timeline-scroll";
  import { GUTTER_WIDTH_PER_TIMEZONE } from "$lib/calendar/timezone-utils";
  import type { EventColor } from "$lib/calendar/types";
  import {
    CALENDAR_EVENT_RIGHT_GUTTER_PCT,
    dayNameFormatForWidth,
    formatTimeRange,
    getEventColor,
    getHourInTimezone,
    getLocalTimezone,
    getPastEventColor,
    getTimezoneInfo,
  } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { DEFAULT_PLAYBACK_SNAPSHOT, formatPlaybackTime, formatVolumePercent } from "$lib/music/playback";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { isThemeCalendarDark } from "$lib/themes";
  import { cn } from "$lib/utils";
  import type { EventPanelAnchor } from "$lib/utils/responsive";
  import { welcomeCursorHovered } from "$lib/vault/welcome-cursor";
  import { filmWorkday, type FilmSpan } from "$lib/vault/welcome-film";
  import {
    MUSIC_ADD_TARGET,
    MUSIC_BACK_TARGET,
    MUSIC_CURSOR_SCRIPT,
    MUSIC_TOUCH_SCRIPT,
    MUSIC_EVENT,
    MUSIC_PLAYLISTS,
    MUSIC_PHONE_CALENDAR_TARGET,
    MUSIC_SAVE_TARGET,
    MUSIC_SHEET_CLOSE_TARGET,
    MUSIC_BACKDROP_TARGET,
    musicCheckedPlaylist,
    musicPlayerPanelPage,
    musicClock,
    musicCursorCard,
    musicEventCreating,
    musicEventDrawn,
    musicEventDrawnIn,
    musicEventPanelFrame,
    musicEventRail,
    musicFolderTracks,
    musicItemReviewed,
    musicNotification,
    musicNowPlaying,
    musicPanelOpen,
    musicPhase,
    musicPhaseSeconds,
    musicPlaylistCount,
    musicPlaylistSheet,
    musicProjectPicked,
    musicRailRecorded,
    musicReviewGroups,
    musicReviewItem,
    musicReviewOpenHeading,
    musicReviewProgress,
    musicReviewProgressOfTrack,
    musicReviewTreeScroll,
    musicTracks,
    musicTypedTitle,
    type MusicReviewFolder,
    type MusicReviewGroup,
    type MusicScenePlaylist,
    type MusicSceneTrack,
  } from "$lib/vault/welcome-music-scene";

  /**
   * One frame of the welcome scene on Music, drawn with the app's own surfaces. The playlist builder is open on its
   * review: a desktop opens it as a window over the Music panel, with the folder tree beside the review, and a phone as
   * a page above its bottom bar, with the tree below the track and the playlists in a sheet that Add to playlist opens.
   * The review saves a local track to a work playlist and a YouTube video, or a second local track on a phone, to a break playlist. Its way back leaves the
   * player, with nothing loaded, which a click on the dimmed app or the phone's bottom bar closes. Then on the Calendar's day, as the Calendar film draws it, an
   * event is dragged out and its panel gives it the Thesis project, its title, and a playlist for the Focus phases. Once
   * the event's Focus starts on its own, the app's notification says the work track autoplays, and when its break
   * starts, the break track. A phone shows its taps as touches, and a desktop as a mouse pointer that clicks and drags.
   * Every style is a function of `elapsed`, with no CSS transitions.
   */
  let { elapsed, width, height }: { elapsed: number; width: number; height: number } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const theme = getTheme();
  const preferences = getPreferences();
  const showSoundscapes = platformHasCapability(BUILD_PLATFORM_PROFILE, "music.soundscapes");

  /** The title bar on desktop, tall enough for its label; a phone's Calendar section has no top bar. */
  const TOP_BAR_H = mobileShell ? 0 : WELCOME_TITLE_BAR_PX;
  /** The phone's bottom bar, which desktop does not draw. */
  const BOTTOM_BAR_H = mobileShell ? WELCOME_PHONE_BOTTOM_BAR_H : 0;
  /** The phone Calendar's toolbar, which desktop keeps in its title bar's tab. */
  const CALENDAR_TOOLBAR_H = mobileShell ? WELCOME_PHONE_CALENDAR_TOOLBAR_H : 0;
  const HEADER_H = 40;
  const GUTTER_W = GUTTER_WIDTH_PER_TIMEZONE;
  /** The title bar's end padding, as the title bar draws it. */
  const TITLE_BAR_END_PX = 6;
  /** The title bar's tabs: the Calendar alone, as a new vault opens. */
  const TITLE_TABS: readonly WelcomeTitleTab[] = [{ place: null, active: true }];
  /** The app's notification that a phase's music autoplays, drawn as this platform's system shows it. */
  const notificationKind: FilmNotificationKind = mobileShell
    ? "android"
    : BUILD_PLATFORM === "windows"
      ? "windows"
      : "gnome";

  /** The desktop Music modal's largest size, and the room it leaves around itself besides the title bar's height. */
  const PANEL_MAX_W = 1000;
  const PANEL_MAX_H = 680;
  const PANEL_SIDE_GAP = 16;
  const PANEL_BLOCK_GAP = 12;
  /** The player's icon size and stroke, as the player draws its controls. */
  const PLAYER_ICON_SIZE = 14;
  const PLAYER_ICON_STROKE_WIDTH = 1.4;
  /** The phone player's skip and play icons. */
  const PHONE_TRANSPORT_ICON_SIZE = 28;

  /** The shape of a video's thumbnail in the review; a track's artwork is square. */
  const VIDEO_RATIO = 16 / 9;
  /** The room a phone's bottom sheet leaves above itself, and the share of the rest it rises to. */
  const SHEET_TOP_REM = 2.5;
  const SHEET_PEEK_RATIO = 0.6;
  /** How far the builder's tabs fade out where they run past their strip. */
  const TABS_FADE = "linear-gradient(to right, #000 calc(100% - 1.5rem), transparent)";

  /** The Calendar's Focus rail, and the event area it keeps beside it on every event. */
  const RAIL_LEFT = 2;
  const RAIL_W = 6;
  const EVENT_LEFT = RAIL_W + 4;
  const DAY_BORDER_PX = 1;
  const EVENT_GAP_PX = 2;
  const EVENT_TIME_MIN_PX = 32;
  const EVENT_ICONS_MIN_PX = 17;
  /** The Calendar's pulse on a break that is running. */
  const BREAK_PULSE_MS = 1500;
  /** Where the visible part of the day starts, as if the grid were scrolled so the event sits near the top. */
  const VIEW_START = 8 * 60 + 50;

  /** Palette slots, so the drawing follows the active theme's event colors, as the Calendar film picks them. */
  const BLUE = 18;
  const PURPLE = 22;
  const LAVENDER = 20;
  const EATING = 13;
  const EXERCISE = 0;
  /** The Thesis project's color, the eighth swatch of the color picker. */
  const THESIS = 7;

  type SceneTitle = "readSources" | "reviewNotes" | "lunch" | "teamMeeting" | "gym";
  type SceneIcon = "music" | "repeat" | "meeting";
  interface SceneEvent {
    start: number;
    end: number;
    color: EventColor;
    title: SceneTitle;
    icons: readonly SceneIcon[];
  }

  const ICON_ORDER: readonly SceneIcon[] = ["music", "repeat", "meeting"];
  /** The rest of the day around the event the scene opens. */
  const DAY_EVENTS: readonly SceneEvent[] = [
    { start: 8 * 60 + 30, end: 9 * 60 + 30, color: BLUE, title: "readSources", icons: [] },
    { start: 11 * 60 + 30, end: 12 * 60 + 30, color: PURPLE, title: "reviewNotes", icons: [] },
    { start: 13 * 60, end: 14 * 60, color: EATING, title: "lunch", icons: ["repeat"] },
    { start: 14 * 60, end: 15 * 60, color: LAVENDER, title: "teamMeeting", icons: ["repeat", "meeting"] },
    { start: 16 * 60, end: 17 * 60, color: EXERCISE, title: "gym", icons: ["repeat"] },
  ];

  /** The cards of the review's playlists, the two the scene uses first so they stay in view on a short builder. */
  const CARD_ORDER: readonly MusicScenePlaylist[] = ["workFocus", "breakCalm", "workGanbare", "breakActive"];
  const REVIEW_GROUPS = musicReviewGroups(mobileShell);

  const now = new Date();
  const sceneDate = filmWorkday(now);
  const timezone = getLocalTimezone();
  const timezoneLabel = getTimezoneInfo(timezone).acronym;

  const canvasW = $derived(width - 2 * BEZEL);
  const canvasH = $derived(height - 2 * BEZEL);
  const calendarDark = $derived(isThemeCalendarDark(theme.current));

  const panelPage = $derived(musicPlayerPanelPage(elapsed, mobileShell));
  /**
   * Where the Music panel shows over the canvas. A desktop centers the player over the whole window, and the builder
   * opens over it at the same size. A phone shows the player and the builder as a page above its bottom bar, as its
   * Music page opens.
   */
  const panelFrame = $derived.by<{ left: number; top: number; width: number; height: number }>(() => {
    if (!mobileShell) {
      const panelWidth = Math.min(PANEL_MAX_W, canvasW - PANEL_SIDE_GAP);
      const panelHeight = Math.min(PANEL_MAX_H, canvasH - TOP_BAR_H - PANEL_BLOCK_GAP);
      return { left: (canvasW - panelWidth) / 2, top: (canvasH - panelHeight) / 2, width: panelWidth, height: panelHeight };
    }
    return { left: 0, top: 0, width: canvasW, height: canvasH - BOTTOM_BAR_H };
  });
  /** The builder's tab strip, whose end fades where its tabs run past it. */
  let tabsRoom = $state(0);
  let tabsWidth = $state(0);
  const tabsOverflow = $derived(tabsWidth > tabsRoom);
  /** The room of the review tree's open list, and the height of one of its rows. */
  let treeRoom = $state(0);
  let treeRowHeight = $state(0);
  const openHeading = $derived(musicReviewOpenHeading(elapsed, mobileShell));
  const treeScroll = $derived(musicReviewTreeScroll(elapsed, mobileShell, treeRoom, treeRowHeight));
  /** The control the desktop pointer is on; a phone's touch hovers nothing. */
  const hovered = $derived(mobileShell ? null : welcomeCursorHovered(MUSIC_CURSOR_SCRIPT, elapsed));
  const reviewItem = $derived(musicReviewItem(elapsed, mobileShell));
  const reviewTrack = $derived(musicTracks(reviewItem.source, mobileShell)[reviewItem.row]);
  const reviewProgress = $derived(musicReviewProgress(elapsed, mobileShell));
  const unreviewed = $derived(reviewProgress.total - reviewProgress.reviewed);
  const reviewPlayed = $derived(musicReviewProgressOfTrack(elapsed, mobileShell));
  const checkedPlaylist = $derived(musicCheckedPlaylist(elapsed, mobileShell));
  const playlistSheet = $derived(mobileShell ? musicPlaylistSheet(elapsed) : null);

  const clock = $derived(musicClock(elapsed, mobileShell));
  const phase = $derived(musicPhase(elapsed, mobileShell));
  const focusing = $derived(phase !== null);
  const onBreak = $derived(phase === "short-break" || phase === "long-break");
  const phaseSeconds = $derived(musicPhaseSeconds(elapsed, mobileShell));
  const rail = $derived(musicEventRail(elapsed, mobileShell));
  const recorded = $derived(musicRailRecorded(elapsed, mobileShell));
  const picked = $derived(musicProjectPicked(elapsed, mobileShell));
  const panelOpen = $derived(musicPanelOpen(elapsed, mobileShell));
  const notification = $derived(musicNotification(elapsed, mobileShell));
  const playing = $derived(musicNowPlaying(elapsed, mobileShell));
  const playingTrack = $derived(playing ? musicTracks(playing.source, mobileShell)[playing.row] : null);
  const breakPulse = $derived(0.7 - 0.2 * Math.cos((2 * Math.PI * elapsed) / BREAK_PULSE_MS));
  const eventTitle = $derived(t("vaultSetup.film.writeChapter"));
  /** The event while it is dragged out, typed, and saved. */
  const drawnIn = $derived(musicEventDrawnIn(elapsed, mobileShell));
  const creating = $derived(musicEventCreating(elapsed, mobileShell));
  /** Where the press that drags the event out is, in minutes past its start: on the start line, then smoothly down as the event snaps. */
  const pressMinutes = $derived(musicEventDrawn(elapsed, mobileShell) * (MUSIC_EVENT.end - MUSIC_EVENT.start));
  const drawnMinutes = $derived(
    Math.max(CREATE_SNAP_MINUTES, Math.round(pressMinutes / CREATE_SNAP_MINUTES) * CREATE_SNAP_MINUTES),
  );
  const typedTitle = $derived(musicTypedTitle(elapsed, eventTitle, mobileShell));

  /** The height of the day's grid on screen. */
  const gridH = $derived(canvasH - TOP_BAR_H - BOTTOM_BAR_H - CALENDAR_TOOLBAR_H - HEADER_H);
  const viewMinutes = $derived((gridH / HOUR_PX) * 60);
  const hours = $derived(
    Array.from({ length: Math.ceil(viewMinutes / 60) + 1 }, (_, index) => Math.ceil(VIEW_START / 60) + index)
      .filter((hour) => hour * 60 > VIEW_START && hour * 60 < VIEW_START + viewMinutes),
  );
  const scrollThumb = $derived(
    calendarScrollbarThumb({ scrollTop: (VIEW_START / 60) * HOUR_PX, scrollHeight: 24 * HOUR_PX, clientHeight: gridH }, gridH),
  );
  const dayFormat = $derived(dayNameFormatForWidth(canvasW - GUTTER_W));
  /** The event panel's anchor: the event, in the day's only column. */
  const panelAnchor = $derived.by<EventPanelAnchor>(() => {
    const columnLeft = GUTTER_W + DAY_BORDER_PX + EVENT_LEFT;
    const blockWidth = ((canvasW - columnLeft) * (100 - CALENDAR_EVENT_RIGHT_GUTTER_PCT)) / 100;
    return {
      x: columnLeft + blockWidth,
      y: TOP_BAR_H + CALENDAR_TOOLBAR_H + HEADER_H + y(MUSIC_EVENT.start),
      width: blockWidth,
      height: px(MUSIC_EVENT.end - MUSIC_EVENT.start),
    };
  });

  function playlistName(key: MusicScenePlaylist): string {
    return t(`music.builder.defaultPlaylist.${key}`);
  }

  function playlistIcon(key: MusicScenePlaylist): string {
    return MUSIC_PLAYLISTS.find((entry) => entry.key === key)?.icon ?? "";
  }

  function playlistLookup(key: MusicScenePlaylist): { icon: string; name: string } {
    return { icon: playlistIcon(key), name: playlistName(key) };
  }

  /** A folder's name in the review tree; the linked local folder is the system's own music folder. */
  function folderName(folder: MusicReviewFolder): string {
    switch (folder) {
      case "local": return t("music.title");
      case "youtube": return t("music.builder.youtube");
      case "spotify": return t("music.builder.spotify");
    }
  }

  /** How many tracks a heading of the review tree holds in its folders. */
  function groupCount(group: MusicReviewGroup): number {
    return group.folders.reduce((sum, folder) => sum + musicFolderTracks(folder, mobileShell).length, 0);
  }

  /** A track's length or position as a player shows it: minutes and seconds, with hours when it has them. */
  function duration(seconds: number): string {
    const whole = Math.floor(seconds);
    const hoursPart = Math.floor(whole / 3600);
    const minutes = Math.floor((whole % 3600) / 60);
    const rest = String(whole % 60).padStart(2, "0");
    return hoursPart > 0 ? `${hoursPart}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
  }

  /** A track's artwork or a video's thumbnail, blending its two palette colors. */
  function artwork(track: MusicSceneTrack): string {
    const [from, to] = track.artwork;
    return `linear-gradient(135deg, ${getEventColor(from, theme.current).bg}, ${getEventColor(to, theme.current).bg})`;
  }

  function title(key: SceneTitle): string {
    switch (key) {
      case "readSources": return t("vaultSetup.film.readSources");
      case "reviewNotes": return t("vaultSetup.film.reviewNotes");
      case "lunch": return t("vaultSetup.film.lunch");
      case "teamMeeting": return t("vaultSetup.film.teamMeeting");
      case "gym": return t("vaultSetup.film.gym");
    }
  }

  function y(minuteOfDay: number): number {
    return ((minuteOfDay - VIEW_START) / 60) * HOUR_PX;
  }

  function px(minutes: number): number {
    return (minutes / 60) * HOUR_PX;
  }

  function clockLabel(minuteOfDay: number): string {
    const hour = Math.floor(minuteOfDay / 60);
    const minute = Math.round(minuteOfDay % 60);
    return `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
  }

  function timeRange(start: number, end: number): string {
    return formatTimeRange(clockLabel(start), clockLabel(end), preferences.calendarTimeFormat, "compact");
  }

  function hourLabel(hour: number): string {
    const label = getHourInTimezone(now, hour, timezone, preferences.calendarTimeFormat, "short");
    if (preferences.calendarTimeFormat !== "12h") return label;
    return label.replace(/\b(am|pm)\b$/, (period) => period.toUpperCase());
  }

  function eventColors(color: EventColor | undefined, past: boolean) {
    return preferences.calendarDimPastEvents && past ? getPastEventColor(color, theme.current) : getEventColor(color, theme.current);
  }
</script>


<!-- A sound slider, for playback positions and volume: a rounded track without a thumb, as the real one draws it. -->
{#snippet soundSlider(fraction: number, boxClass = "h-3.5", trackClass = "h-1")}
  <div class={cn("relative", boxClass)}>
    <div class={cn("absolute inset-x-0 top-1/2 -translate-y-1/2 overflow-hidden rounded-full", trackClass)} style:background="color-mix(in srgb, var(--foreground) 22%, transparent)">
      <div class="h-full bg-primary" style:width={`${fraction * 100}%`}></div>
    </div>
  </div>
{/snippet}

{#snippet playerButton(Icon: typeof Music, size: number, strokeWidth: number, dimmed: string | false, boxClass = "size-9")}
  <span class={cn("inline-flex shrink-0 items-center justify-center rounded-md bg-secondary text-secondary-foreground", boxClass, dimmed)}>
    <Icon {size} {strokeWidth} />
  </span>
{/snippet}

<!-- The desktop player with nothing loaded, as the player draws its launcher, empty media, and idle controls. -->
{#snippet playerPage()}
  {@const volume = DEFAULT_PLAYBACK_SNAPSHOT.volume}
  <div class="flex h-full min-h-0 flex-col">
    <div class="flex h-(--toolbar-h) shrink-0 items-center px-2">
      <span class="inline-flex h-7 items-center gap-1.5 rounded-md bg-secondary px-2.5 text-[0.8rem] font-medium text-secondary-foreground">
        <ListMusic size={PLAYER_ICON_SIZE} strokeWidth={1.5} />
        <span class="truncate">{t("music.launcher.playlists")}</span><ChevronDown size={12} />
      </span>
    </div>
    <div class="min-h-0 flex-1"></div>
    <div class="shrink-0 p-2">
      <div class="flex items-center gap-2 text-[0.733333rem] tabular-nums text-muted-foreground">
        <span>{formatPlaybackTime(DEFAULT_PLAYBACK_SNAPSHOT.positionMs)}</span>
        <div class="min-w-0 flex-1 opacity-50">{@render soundSlider(0)}</div>
        <span>{formatPlaybackTime(DEFAULT_PLAYBACK_SNAPSHOT.durationMs)}</span>
      </div>
      <div class="mt-2 flex flex-wrap items-center justify-between gap-3">
        <div class="flex items-center gap-2">
          {#each [SkipBack, PlayIcon, SkipForward] as Icon, index (index)}
            {@render playerButton(Icon, PLAYER_ICON_SIZE, PLAYER_ICON_STROKE_WIDTH, "opacity-50", "size-[34px]")}
          {/each}
          {@render playerButton(Shuffle, PLAYER_ICON_SIZE, PLAYER_ICON_STROKE_WIDTH, "opacity-50")}
        </div>
        <div class="flex items-center gap-2">
          <span class="flex items-center gap-2 text-[0.8rem] text-muted-foreground">
            <span class="w-36">{@render soundSlider(volume)}</span>
            <span class="inline-flex h-8 w-10 items-center justify-center tabular-nums">{formatVolumePercent(volume)}</span>
          </span>
          {@render playerButton(AudioLines, 15, 1.5, false)}
          {@render playerButton(SlidersHorizontal, PLAYER_ICON_SIZE, 1.6, "opacity-45")}
          {@render playerButton(ListTodo, 15, 2, false)}
          {@render playerButton(ListMusic, PLAYER_ICON_SIZE, PLAYER_ICON_STROKE_WIDTH, false)}
        </div>
      </div>
    </div>
  </div>
{/snippet}

{#snippet phoneIconButton(Icon: typeof Music, dimmed: boolean, active = false)}
  <span class={cn(MUSIC_MOBILE_ICON_BUTTON, active && "text-primary", dimmed && "opacity-40")}>
    <Icon size={MUSIC_MOBILE_ICON_SIZE} strokeWidth={MUSIC_MOBILE_ICON_STROKE} />
  </span>
{/snippet}

{#snippet phoneSkip(Icon: typeof Music)}
  <span class="inline-flex size-14 shrink-0 items-center justify-center opacity-40">
    <Icon size={PHONE_TRANSPORT_ICON_SIZE} fill="currentColor" strokeWidth={0} />
  </span>
{/snippet}

<!-- The phone's player with nothing loaded: its playlist menu, empty artwork, and idle controls. -->
{#snippet phonePlayerPage()}
  <div class="flex h-full min-h-0 flex-col px-4 pb-8">
    <div class="-mr-3 -ml-1 flex shrink-0 items-center gap-1 pt-2">
      <span class="-ml-2 flex min-w-0 flex-1">
        <span class="inline-flex min-h-12 min-w-0 items-center gap-1 px-3 font-semibold">
          <span class="truncate">{t("music.launcher.choosePlaylist")}</span><ChevronDown size={14} class="shrink-0" />
        </span>
      </span>
      {#if showSoundscapes}{@render phoneIconButton(AudioLines, false)}{/if}
      {@render phoneIconButton(ListTodo, false)}
      {@render phoneIconButton(ListMusic, false)}
    </div>
    <div class="phone-media relative flex min-h-0 flex-1 items-center justify-center">
      <div class="phone-artwork grid place-items-center rounded-2xl bg-secondary text-muted-foreground"><Music size={56} strokeWidth={1.2} /></div>
    </div>
    <p class="shrink-0 truncate text-xl font-semibold">{t("music.mobile.nothingPlaying")}</p>
    <div class="mt-3 shrink-0">
      <div class="opacity-50">{@render soundSlider(0, "h-4")}</div>
      <div class="mt-1 flex justify-between text-panel-detail tabular-nums text-muted-foreground">
        <span>{formatPlaybackTime(DEFAULT_PLAYBACK_SNAPSHOT.positionMs)}</span>
        <span>{formatPlaybackTime(DEFAULT_PLAYBACK_SNAPSHOT.durationMs)}</span>
      </div>
    </div>
    <div class="-mx-3 mt-2 flex shrink-0 items-center justify-between">
      {@render phoneIconButton(Shuffle, true, true)}
      {@render phoneSkip(SkipBack)}
      <span class="inline-flex size-16 shrink-0 items-center justify-center rounded-full bg-primary text-primary-foreground opacity-50">
        <PlayIcon size={PHONE_TRANSPORT_ICON_SIZE} fill="currentColor" strokeWidth={0} class="translate-x-[6%]" />
      </span>
      {@render phoneSkip(SkipForward)}
      {@render phoneIconButton(SlidersHorizontal, true)}
    </div>
  </div>
{/snippet}

{#snippet checkbox(checked: boolean)}
  <span class="relative inline-grid size-4 shrink-0 place-items-center" aria-hidden="true">
    <span
      class={cn(
        "grid size-full place-items-center rounded-sm border",
        checked ? "border-primary bg-primary text-primary-foreground" : "border-foreground/25 text-transparent",
      )}
    >
      {#if checked}<Check size={11} strokeWidth={2.5} />{/if}
    </span>
  </span>
{/snippet}

{#snippet builderTab(Icon: typeof Music, label: string, active: boolean, count: number)}
  <span class={cn("builder-tab inline-flex shrink-0 items-center gap-1.5 rounded-full px-3 text-panel font-medium", active ? "bg-background text-foreground" : "text-muted-foreground")}>
    <Icon size={13} class="shrink-0" />{label}
    {#if count > 0}
      <span
        class="shrink-0 rounded-full px-1.5 py-0.5 text-panel-detail font-semibold leading-none tabular-nums text-foreground"
        style:background="color-mix(in srgb, var(--primary) 14%, transparent)"
      >{count}</span>
    {/if}
  </span>
{/snippet}

<!-- The builder's header: its tabs on Review, after a phone's back button or before a desktop window's close button. -->
{#snippet builderHeader()}
  <header class={cn("builder-header flex shrink-0 items-center px-3", mobileShell ? "phone gap-2" : "gap-3")}>
    {#if mobileShell}
      <span class="shrink-0 rounded-full bg-secondary/55 p-0.5">
        <span data-cursor={MUSIC_BACK_TARGET} class="grid size-8 place-items-center rounded-full bg-background"><ChevronLeft size={18} /></span>
      </span>
    {/if}
    <div class="flex min-w-0 flex-1">
      <div class="min-w-0 overflow-hidden rounded-full bg-secondary/55 p-0.5">
        <div
          class="overflow-hidden rounded-full"
          bind:clientWidth={tabsRoom}
          style:mask-image={tabsOverflow ? TABS_FADE : undefined}
        >
          <div class="flex w-max items-center gap-0.5" bind:offsetWidth={tabsWidth}>
            {@render builderTab(ListChecks, t("music.builder.review"), true, unreviewed)}
            {@render builderTab(ListMusic, t("music.builder.playlists"), false, 0)}
            {@render builderTab(RadioTower, t("music.builder.sources"), false, 0)}
            {#if showSoundscapes}{@render builderTab(AudioLines, t("music.builder.soundscapes"), false, 0)}{/if}
          </div>
        </div>
      </div>
    </div>
    {#if !mobileShell}
      <span
        data-cursor={MUSIC_BACK_TARGET}
        class={cn("grid size-7 shrink-0 place-items-center rounded-lg", hovered === MUSIC_BACK_TARGET ? "bg-secondary text-foreground" : "text-muted-foreground")}
      ><X size={16} /></span>
    {/if}
  </header>
{/snippet}

<!-- The review's folder tree, with its search and the buttons that show ignored music and refresh it. -->
{#snippet reviewTree()}
  <div class="shrink-0 p-2">
    <div class="field flex items-center gap-2 px-2.5">
      <Search size={13} class="shrink-0 text-muted-foreground" />
      <span class="min-w-0 flex-1 truncate text-panel text-muted-foreground">{t("music.builder.searchReviewTree")}</span>
      <span class="grid h-6 w-6 shrink-0 place-items-center rounded-full text-muted-foreground"><EyeOff size={12} /></span>
      <span class="grid h-6 w-6 shrink-0 place-items-center rounded-full text-muted-foreground"><RefreshCw size={12} /></span>
    </div>
  </div>
  <div class="flex min-h-0 flex-1 flex-col overflow-hidden pb-2">
    {#each REVIEW_GROUPS as group (group.heading)}
      {@const open = openHeading === group.heading}
      <div class="tree-rows shrink-0">
        <div class="relative flex h-8 min-w-0 items-center rounded-lg" bind:offsetHeight={treeRowHeight}>
          {@render treeArrow(true, open)}
          {@render treeName(group.heading === "local" ? t("music.builder.localMusicOnThisDevice") : t("music.builder.online"), groupCount(group))}
          {#if group.heading === "online"}
            <span class="mr-1 grid h-6 w-6 shrink-0 place-items-center rounded-full text-muted-foreground"><Plus size={13} /></span>
          {/if}
        </div>
      </div>
      {#if open}
        <div class="tree-rows min-h-0 shrink overflow-hidden" bind:clientHeight={treeRoom}>
          <div style:transform={treeScroll > 0 ? `translateY(${-treeScroll}px)` : undefined}>
            {#each group.folders as folder (folder)}
              {@const tracks = musicFolderTracks(folder, mobileShell)}
              <div class="relative flex h-8 min-w-0 items-center rounded-lg pl-3">
                {@render treeArrow(tracks.length > 0, true)}
                <span class={cn("grid h-full w-7 shrink-0 place-items-center", tracks.length === 0 && "opacity-50")}>{@render checkbox(false)}</span>
                {@render treeName(folderName(folder), tracks.length)}
              </div>
              {#each tracks as track, row (track.title)}
                {@const active = reviewItem.source === folder && reviewItem.row === row}
                <div class={cn("relative flex h-8 min-w-0 items-center rounded-lg pl-13", active && "bg-primary/10 text-foreground")}>
                  <span class="grid h-full w-7 shrink-0 place-items-center">{@render checkbox(false)}</span>
                  <span class="flex min-w-0 flex-1 items-center pr-2">
                    <span class="review-list-text min-w-0 flex-1 truncate">{track.title}</span>
                    {#if folder !== "spotify" && musicItemReviewed(elapsed, folder, row, mobileShell)}
                      <span class="ml-2 grid h-5 w-5 shrink-0 place-items-center text-primary"><Check size={12} strokeWidth={2.5} /></span>
                    {/if}
                  </span>
                </div>
              {/each}
            {/each}
          </div>
        </div>
      {/if}
    {/each}
  </div>
{/snippet}

<!-- The arrow cell of a heading or folder in the tree, empty when it holds nothing to open. -->
{#snippet treeArrow(shown: boolean, open: boolean)}
  <span class="grid h-8 w-7 shrink-0 place-items-center text-muted-foreground">
    {#if shown}<ChevronRight size={13} class={cn(open && "rotate-90")} />{/if}
  </span>
{/snippet}

{#snippet treeName(name: string, count: number)}
  <span class="flex min-w-0 flex-1 items-center pr-2">
    <span class="review-list-text min-w-0 flex-1 truncate font-medium">{name}</span>
    <span class="shrink-0 text-panel-detail tabular-nums text-muted-foreground">{count}</span>
  </span>
{/snippet}

{#snippet playlistCard(key: MusicScenePlaylist)}
  {@const checked = checkedPlaylist === key}
  <div class={cn("relative flex min-w-0 items-center gap-2 rounded-lg px-3 py-2.5", checked ? "bg-primary/10" : "bg-secondary/35")}>
    <span class="flex min-w-0 flex-1 items-center gap-3">
      <span class="grid h-8 w-8 shrink-0 place-items-center text-foreground"><MusicPlaylistIcon icon={playlistIcon(key)} size={15} /></span>
      <span class="min-w-0 flex-1">
        <strong class="review-list-text block truncate font-medium">{playlistName(key)}</strong>
        <span class="block text-panel-detail tabular-nums text-muted-foreground">{t("music.tracks", musicPlaylistCount(elapsed, key, mobileShell))}</span>
      </span>
    </span>
    <span data-cursor={musicCursorCard(key)} class="grid h-6 w-6 shrink-0 place-items-center">{@render checkbox(checked)}</span>
  </div>
{/snippet}

<!-- The playlists the open track can join, with the heading's close button when a phone's sheet holds them. -->
{#snippet classifyBody()}
  <div class="shrink-0 p-3">
    <div class="flex items-center gap-2">
      <h2 class="min-w-0 flex-1 truncate text-sm font-semibold">{t("music.builder.classifyPlaylists")}</h2>
      {#if mobileShell}
        <span data-cursor={MUSIC_SHEET_CLOSE_TARGET} class="grid h-8 w-8 shrink-0 place-items-center rounded-lg text-muted-foreground"><X size={16} /></span>
      {/if}
    </div>
    <div class="mt-2 flex flex-wrap items-center gap-2">
      <span class="inline-flex h-8 items-center gap-1.5 rounded-full bg-primary px-3 text-xs font-medium text-primary-foreground"><ListPlus size={14} />{t("music.builder.newPlaylist")}</span>
      <span class="inline-flex h-8 items-center gap-1.5 rounded-full bg-secondary px-3 text-xs font-medium text-foreground"><Pencil size={13} />{t("music.builder.managePlaylists")}</span>
    </div>
  </div>
  <div class="min-h-0 flex-1 overflow-hidden px-3">
    <!-- A desktop's cards keep at least two columns, so both playlists the scene picks stay in view in its smallest window. -->
    <div class={cn("grid gap-2 pb-3", !mobileShell && "playlist-columns")}>
      {#each CARD_ORDER as key (key)}{@render playlistCard(key)}{/each}
    </div>
  </div>
{/snippet}

<!-- The review's open track with its player, then its playlists, which a phone keeps behind a button above the tree. -->
{#snippet reviewWorkspace()}
  <section class="review-audition shrink-0 px-4 pb-3 pt-2">
    <div class="review-toolbar flex items-center justify-between gap-3">
      <p class="min-w-0 flex-1 truncate text-xs font-medium text-muted-foreground">
        {t("music.builder.reviewProgress", reviewProgress.reviewed, reviewProgress.total)}
      </p>
      <div class="review-toolbar-actions flex flex-wrap items-center justify-end gap-x-3 gap-y-1">
        <span class="review-toolbar-action inline-flex h-8 items-center gap-1.5 rounded-md px-2 text-xs text-foreground"><PlayIcon size={13} />{t("music.builder.reviewAutoplayOn")}</span>
        <span class="review-toolbar-action inline-flex h-8 items-center gap-1.5 rounded-md px-2 text-xs text-foreground"><Scissors size={13} />{t("music.skipParts.title")}</span>
        <span class="review-toolbar-action inline-flex h-8 items-center gap-1.5 rounded-md px-2 text-xs text-foreground"><Eye size={13} />{t("music.builder.ignoreOff")}</span>
      </div>
    </div>

    <div class="review-player mt-4 flex min-w-0 items-center gap-4">
      <div
        data-cursor="music-review-media"
        class="review-media relative shrink-0 overflow-hidden rounded-xl"
        style:--media-ratio={reviewItem.source === "youtube" ? VIDEO_RATIO : 1}
        style:background={artwork(reviewTrack)}
      ></div>
      <div class="min-w-0 flex-1">
        <h2 class="truncate text-base font-semibold">{reviewTrack.title}</h2>
        <p class="mt-0.5 truncate text-xs text-muted-foreground">{reviewTrack.artist}</p>
        <div class="mt-4 flex items-center gap-3">
          <div class="min-w-0 flex-1 text-xs tabular-nums text-muted-foreground">
            {@render soundSlider(reviewPlayed, "h-4", "h-[0.3rem]")}
            <div class="mt-1 flex justify-between">
              <span>{duration(reviewPlayed * reviewTrack.seconds)}</span>
              <span>{duration(reviewTrack.seconds)}</span>
            </div>
          </div>
          <span class="review-play grid shrink-0 place-items-center rounded-full bg-primary text-primary-foreground">
            <PauseIcon size={18} fill="currentColor" />
          </span>
        </div>
      </div>
    </div>
  </section>

  {#if mobileShell}
    <div class="shrink-0 px-3 pt-2">
      <div data-cursor={MUSIC_ADD_TARGET} class="flex h-11 w-full items-center gap-2.5 rounded-lg bg-secondary px-3 text-xs font-medium text-secondary-foreground">
        <ListPlus size={15} class="shrink-0" />
        <span class="shrink-0">{t("music.builder.addToPlaylistSheet")}</span>
        <span class="min-w-0 flex-1 truncate text-right text-muted-foreground">{checkedPlaylist ? playlistName(checkedPlaylist) : ""}</span>
        <ChevronUp size={14} class="shrink-0 text-muted-foreground" />
      </div>
    </div>
    <div class="flex min-h-0 flex-1 flex-col">{@render reviewTree()}</div>
  {:else}
    {@render classifyBody()}
  {/if}

  <div class="grid shrink-0 grid-cols-2 gap-3 p-3">
    <span class="review-action border border-border/70 bg-background text-foreground">{t("music.builder.skipTrack")}</span>
    <span data-cursor={MUSIC_SAVE_TARGET} class={cn("review-action", checkedPlaylist ? "bg-primary text-primary-foreground" : "bg-secondary text-muted-foreground")}>
      <Check size={14} />{t("music.builder.saveAndContinue")}<ChevronRight size={14} />
    </span>
  </div>
{/snippet}

<!-- The playlist builder on its review, with the folder tree beside it on a desktop. -->
{#snippet builderPage()}
  <div class="builder flex h-full min-h-0 flex-col bg-(--cal-bg) text-foreground">
    {@render builderHeader()}
    <div class={cn("min-h-0 flex-1", mobileShell ? "flex flex-col" : "builder-columns grid")}>
      {#if !mobileShell}
        <aside class="builder-tree flex min-h-0 min-w-0 flex-col">{@render reviewTree()}</aside>
        <div class="flex min-h-0 min-w-0 flex-col">{@render reviewWorkspace()}</div>
      {:else}
        {@render reviewWorkspace()}
      {/if}
    </div>
  </div>
{/snippet}

{#snippet eventBlock(
  start: number,
  end: number,
  color: EventColor | undefined,
  label: string,
  past: boolean,
  outline: boolean,
  eventBelow: boolean,
  icons: readonly SceneIcon[],
)}
  {@const colors = outline ? getEventColor(color, theme.current) : eventColors(color, past)}
  {@const shownIcons = px(end - start) >= EVENT_ICONS_MIN_PX ? ICON_ORDER.filter((icon) => icons.includes(icon)) : []}
  <div
    class="absolute left-0 flex overflow-hidden rounded text-[0.8rem] leading-tight"
    style:width={`${100 - CALENDAR_EVENT_RIGHT_GUTTER_PCT}%`}
    style:top={`${y(start)}px`}
    style:height={`${px(end - start) - (eventBelow ? EVENT_GAP_PX : 0)}px`}
    style:background-color={colors.bg}
    style:color={colors.text}
    style:outline={outline ? `2px solid color-mix(in oklab, ${colors.bg} 65%, ${calendarDark ? "white" : "black"})` : undefined}
    style:z-index={outline ? 10 : 3}
  >
    <div class="relative min-w-0 flex-1 overflow-hidden px-1 py-0.5">
      {#if shownIcons.length > 0}
        <div class="absolute right-1 flex items-center gap-0.5" style:top="5px" style:color={`color-mix(in srgb, ${colors.text} 70%, ${colors.bg})`}>
          {#each shownIcons as icon (icon)}
            {#if icon === "music"}
              <Music size={9} class="shrink-0" />
            {:else if icon === "repeat"}
              <Repeat size={9} class="shrink-0" />
            {:else}
              <Users size={9} class="shrink-0" />
            {/if}
          {/each}
        </div>
      {/if}
      <div class="truncate font-medium" class:pr-5={shownIcons.length > 0}>{label}</div>
      {#if px(end - start) >= EVENT_TIME_MIN_PX}
        <div class="truncate" style:color={`color-mix(in srgb, ${colors.text} 80%, ${colors.bg})`}>{timeRange(start, end)}</div>
      {/if}
    </div>
  </div>
{/snippet}

{#snippet focusRail(start: number, end: number, focus: readonly FilmSpan[], breaks: readonly FilmSpan[], activeBreak: boolean)}
  {@const length = end - start}
  <div
    class="pointer-events-none absolute z-3 overflow-hidden"
    style:left={`${RAIL_LEFT}px`}
    style:width={`${RAIL_W}px`}
    style:top={`${y(start)}px`}
    style:height={`${px(length)}px`}
    style:background-color="var(--cal-timeline-rail)"
    style:border-radius="3px"
  >
    {#each focus as band (band.start)}
      <div
        class="absolute inset-x-0"
        style:top={`${((band.start - start) / length) * 100}%`}
        style:height={`${((band.end - band.start) / length) * 100}%`}
        style:background-color="var(--cal-timeline-focus)"
      ></div>
    {/each}
    {#each breaks as band, index (index)}
      <div
        class="absolute inset-x-0"
        style:top={`${((band.start - start) / length) * 100}%`}
        style:height={`${((band.end - band.start) / length) * 100}%`}
        style:background-color="var(--cal-timeline-break)"
        style:opacity={activeBreak && clock >= band.start && clock < band.end ? breakPulse : undefined}
      ></div>
    {/each}
  </div>
{/snippet}

{#snippet ring(size: number, trackClass: string, progressClass: string)}
  <PomodoroProgressRing
    active={focusing}
    remainingSeconds={phaseSeconds.remaining}
    totalSeconds={phaseSeconds.total}
    paused={false}
    pausedPulseAmount={null}
    {size}
    {trackClass}
    {progressClass}
  />
{/snippet}

{#snippet titleRing()}
  {@render ring(WELCOME_TITLE_RING_SIZE, WELCOME_TITLE_RING_TRACK_CLASS, WELCOME_TITLE_RING_PROGRESS_CLASS)}
{/snippet}

<div class="rounded-3xl bg-foreground/6 p-1.5">
  <div
    class="relative flex flex-col overflow-hidden rounded-2xl bg-(--cal-bg) text-foreground"
    style:width={`${canvasW}px`}
    style:height={`${canvasH}px`}
  >
    {#if !mobileShell}
      <!-- The title bar's Calendar tab and utilities, with its Focus ring running with Focus and Music lit while its modal is open. -->
      <WelcomeTitleBar
        height={TOP_BAR_H}
        endPadding={TITLE_BAR_END_PX}
        tabs={TITLE_TABS}
        ring={titleRing}
        musicOpen={panelPage !== null}
      />
    {/if}

    <!-- The Music panel over the Calendar: the player in a centered modal over the dimmed app, or a phone's page above its bottom bar. -->
    {#if panelPage !== null}
      {#if !mobileShell}
        <div class="surface-backdrop absolute inset-0 z-40">
          <!-- The dimmed strip above the modal, where the pointer clicks to close it. -->
          <div data-cursor={MUSIC_BACKDROP_TARGET} class="absolute inset-x-0 top-0" style:height={`${panelFrame.top}px`}></div>
        </div>
      {/if}
      <div
        class={cn("absolute z-50 overflow-hidden bg-(--cal-bg)", !mobileShell && "rounded-floating border border-border shadow-floating")}
        style:left={`${panelFrame.left}px`}
        style:top={`${panelFrame.top}px`}
        style:width={`${panelFrame.width}px`}
        style:height={`${panelFrame.height}px`}
      >
        {#if !mobileShell}
          {@render playerPage()}
        {:else if panelPage === "player"}
          {@render phonePlayerPage()}
        {:else}
          {@render builderPage()}
        {/if}
      </div>
    {/if}

    {#if !mobileShell && panelPage === "builder"}
      <!-- The desktop's playlist builder, a window over the player, which already dims the app. -->
      <div
        class="surface-dialog absolute z-70 overflow-hidden"
        style:left={`${panelFrame.left}px`}
        style:top={`${panelFrame.top}px`}
        style:width={`${panelFrame.width}px`}
        style:height={`${panelFrame.height}px`}
      >
        {@render builderPage()}
      </div>
    {/if}

    <!-- The Calendar's day, as the Calendar film draws it, with the event the panel gives its music. -->
    <div class="relative min-h-0 flex-1">
      <div class="absolute inset-0 isolate flex flex-col bg-(--cal-bg)">
        {#if mobileShell}<WelcomePhoneCalendarToolbar date={sceneDate} viewDays={1} />{/if}
        <div class="flex shrink-0 border-b border-sidebar" style:height={`${HEADER_H}px`}>
          <span class="flex shrink-0 items-center justify-center text-[0.866667rem]" style:width={`${GUTTER_W}px`}>{timezoneLabel}</span>
          <WelcomeDayHeaderLabel date={sceneDate} format={dayFormat} />
        </div>

        <div class="relative flex min-h-0 flex-1 overflow-hidden">
          {#if scrollThumb.height > 0}
            <div class="absolute inset-y-0 right-0 z-48" style:width={`${CALENDAR_SCROLLBAR_TRACK_PX}px`}>
              <div
                class="absolute inset-x-0.5 rounded-full"
                style:top={`${scrollThumb.top}px`}
                style:height={`${scrollThumb.height}px`}
                style:background-color="var(--cal-scrollbar-thumb, var(--muted))"
              ></div>
            </div>
          {/if}
          <div class="relative shrink-0" style:width={`${GUTTER_W}px`}>
            {#each hours as hour (hour)}
              <span
                class="absolute -translate-x-1/2 whitespace-nowrap text-[0.733333rem] leading-none antialiased"
                style:top={`calc(${y(hour * 60)}px - 0.45em)`}
                style:left={preferences.calendarTimeFormat === "12h" ? "calc(50% - 0.2px)" : "50%"}
                style:color="var(--cal-time-label)"
              >{hourLabel(hour)}</span>
            {/each}
          </div>

          <div class="relative min-w-0 flex-1" style:border-left="1px solid var(--cal-gridline)">
            <div class="pointer-events-none absolute inset-0 z-1">
              {#each hours as hour (hour)}
                <div class="absolute inset-x-0 h-0 border-b border-(--cal-gridline)" style:top={`${y(hour * 60)}px`}></div>
              {/each}
            </div>

            {#if rail}
              {@render focusRail(rail.start, rail.end, recorded, rail.breaks, onBreak)}
            {/if}

            <div class="absolute inset-y-0 right-0" style:left={`${EVENT_LEFT}px`}>
              {#each DAY_EVENTS as event (event.start)}
                {@render eventBlock(
                  event.start,
                  event.end,
                  event.color,
                  title(event.title),
                  event.end <= clock,
                  false,
                  DAY_EVENTS.some((other) => other.start === event.end),
                  event.icons,
                )}
              {/each}
              {#if creating}
                {@render eventBlock(
                  MUSIC_EVENT.start,
                  MUSIC_EVENT.start + drawnMinutes,
                  picked ? THESIS : undefined,
                  typedTitle || (picked ? t("vaultSetup.film.thesisProject") : t("calendar.event.noTitle")),
                  false,
                  true,
                  false,
                  picked ? ["music"] : [],
                )}
              {:else if drawnIn}
                {@render eventBlock(MUSIC_EVENT.start, MUSIC_EVENT.end, THESIS, eventTitle, false, false, false, ["music"])}
              {/if}

              <!-- The drawn event's resize knobs, as a phone shows them from the start of the drawing until Save. -->
              {#if mobileShell && creating}
                <div
                  class="pointer-events-none absolute left-0"
                  style:width={`${100 - CALENDAR_EVENT_RIGHT_GUTTER_PCT}%`}
                  style:top={`${y(MUSIC_EVENT.start)}px`}
                  style:height={`${px(drawnMinutes)}px`}
                  style:z-index="11"
                  style:--knob-color={getEventColor(picked ? THESIS : undefined, theme.current).bg}
                >
                  <div class="resize-knob absolute left-0 top-0"></div>
                  <div class="resize-knob absolute bottom-0 right-0"></div>
                </div>
              {/if}

              <!-- The spot the pointer presses and drags, following the event's growing edge. -->
              <span
                data-cursor="music-create-edge"
                class="pointer-events-none absolute left-3/5 size-px"
                style:top={`${y(MUSIC_EVENT.start + pressMinutes)}px`}
              ></span>
            </div>

            <div class="pointer-events-none absolute inset-x-0" style:top={`${y(clock)}px`} style:z-index="46">
              <div class="absolute size-2.5 shrink-0 rounded-full" style:background-color="var(--cal-current-time)" style:left="-5px" style:top="-5px"></div>
              <div class="absolute inset-x-0 h-[2.3px]" style:background-color="var(--cal-current-time)" style:top="-1.15px"></div>
            </div>
          </div>
        </div>

        {#if mobileShell}
          <WelcomePhoneCalendarCorner active={focusing} remainingSeconds={phaseSeconds.remaining} totalSeconds={phaseSeconds.total} />
        {/if}
      </div>
    </div>

    {#if mobileShell}
      <!-- The phone's bottom bar, with Music selected while its page shows. The
        touch closes the page from the Calendar item, as the phone does. -->
      <WelcomePhoneBottomBar
        current={panelPage !== null ? "music" : "calendar"}
        cursors={{ calendar: MUSIC_PHONE_CALENDAR_TARGET }}
      />
    {/if}

    {#if playlistSheet}
      <!-- The sheet with the playlists the open track can join, over the dimmed page and its bottom bar, as a phone opens it. -->
      <div class="sheet-backdrop absolute inset-0 z-70" style:opacity={playlistSheet.backdrop}></div>
      <div class="pointer-events-none absolute inset-x-0 bottom-0 z-70 flex flex-col justify-end" style:top={`${SHEET_TOP_REM}rem`}>
        <div
          class="playlist-sheet flex min-h-0 flex-col overflow-hidden rounded-t-sheet"
          style:max-height={`${SHEET_PEEK_RATIO * 100}%`}
          style:transform={playlistSheet.rise < 1 ? `translateY(${(1 - playlistSheet.rise) * 100}%)` : undefined}
        >
          <div class="sheet-handle"><span class="sheet-grabber"></span></div>
          {@render classifyBody()}
        </div>
      </div>
    {/if}

    <!-- The app's notification as the system shows it, saying which track the phase's playlist autoplays. -->
    {#if notification > 0 && playing && playingTrack}
      <WelcomeFilmNotification
        kind={notificationKind}
        shown={notification}
        title={eventTitle}
        body={t("vaultSetup.music.playingNotice", playingTrack.title, playlistName(playing.playlist))}
      />
    {/if}

    <!-- The event panel, where the Thesis project gives the event its music for each phase. -->
    {#if panelOpen}
      <WelcomeFilmEventPanel
        frame={musicEventPanelFrame(elapsed, eventTitle, playlistLookup, mobileShell)}
        canvasWidth={canvasW}
        canvasHeight={canvasH}
        titleBarHeight={TOP_BAR_H}
        anchor={panelAnchor}
        date={sceneDate}
        start={MUSIC_EVENT.start}
        end={MUSIC_EVENT.end}
        projectColor={THESIS}
        title={eventTitle}
        {hovered}
      />
    {/if}

    <WelcomeCursor
      script={mobileShell ? MUSIC_TOUCH_SCRIPT : MUSIC_CURSOR_SCRIPT}
      {elapsed}
      width={canvasW}
      kind={mobileShell ? "touch" : "pointer"}
    />
  </div>
</div>

<style>
  /* The builder's header, columns, and list text, as the builder page sets them. */
  .builder,
  .playlist-sheet {
    --review-list-font-size: calc(var(--panel-font-size) * 0.9375);
  }

  .builder {
    container-type: size;
  }

  .builder-header {
    padding-block: 0.375rem;
    border-bottom: 1px solid color-mix(in srgb, var(--border) 46%, transparent);
  }

  .builder-header.phone {
    padding-block: 0.5rem;
  }

  .builder-tab {
    height: 1.75rem;
  }

  .builder-header.phone .builder-tab {
    height: 2rem;
  }

  .builder-columns {
    grid-template-columns: minmax(14rem, 0.72fr) minmax(22rem, 2fr);
    grid-template-rows: minmax(0, 1fr);
  }

  .builder-tree {
    border-right: 1px solid color-mix(in srgb, var(--border) 46%, transparent);
  }

  .review-list-text {
    font-size: var(--review-list-font-size);
    line-height: 1.5;
  }

  .review-action {
    display: inline-flex;
    min-height: 2.25rem;
    align-items: center;
    justify-content: center;
    gap: 0.375rem;
    border-radius: 0.5rem;
    padding: 0 0.5rem;
    font-size: var(--text-xs);
    font-weight: 600;
  }

  /* The review tree's rows, which leave the room of its scrollbar at their end. */
  .tree-rows {
    padding-right: calc(0.375rem + var(--app-scrollbar-size));
    padding-left: 0.375rem;
  }

  /* The open track's picture keeps its shape inside a largest width and height, as the review draws it. */
  .review-media {
    --media-max-width: calc(7rem * 16 / 9);
    --media-max-height: 7rem;
    aspect-ratio: var(--media-ratio);
    width: min(var(--media-max-width), calc(var(--media-max-height) * var(--media-ratio)));
  }

  .review-play {
    width: 38px;
    height: 38px;
  }

  .playlist-columns {
    grid-template-columns: repeat(auto-fit, minmax(min(12rem, calc(50% - 0.25rem)), 1fr));
  }

  /* The review's own rules for a narrow builder. */
  @container (width < 620px) {
    .review-toolbar {
      flex-wrap: wrap;
      gap: 0 0.375rem;
    }

    .review-toolbar > p {
      flex-basis: 7rem;
    }

    .review-toolbar-actions {
      column-gap: 0.125rem;
      justify-content: flex-start;
    }

    .review-toolbar-action {
      gap: 0.25rem;
      padding-inline: 0.375rem;
    }

    .review-audition {
      padding: 0.625rem;
    }

    .review-media {
      --media-max-width: 9.3333rem;
    }
  }

  @container (width < 380px) {
    .review-player {
      align-items: flex-start;
    }

    .review-media {
      --media-max-width: 6.6667rem;
      --media-max-height: 5rem;
    }

    .review-play {
      width: 30px;
      height: 30px;
    }
  }

  /* The phone player's square artwork, as large as its room allows. The room above it gives up what the larger text of
     its playlist menu takes. */
  .phone-media {
    padding-block: max(0rem, calc(1rem - (1.5rem - 0.784rem * var(--type-scale)))) 1rem;
    container-type: size;
  }

  .phone-artwork {
    width: min(100cqw, 100cqh);
    height: min(100cqw, 100cqh);
  }

  /* The phone's playlist sheet, as the bottom sheet draws it with its larger text. Its own compositor layer keeps
     Android WebView from painting the backdrop twice behind it, which would leave a darker band above the sheet. */
  .sheet-backdrop {
    background: var(--sheet-backdrop);
  }

  .playlist-sheet {
    --panel-font-size: var(--paragraph-font-size);
    --panel-detail-font-size: calc(var(--paragraph-font-size) * 0.875);
    border-top: 1px solid var(--border);
    background: var(--popover);
    box-shadow: var(--floating-shadow);
    color: var(--popover-foreground);
    font-size: var(--panel-font-size);
    line-height: 1.5;
    will-change: opacity;
  }

  .sheet-handle {
    display: flex;
    flex: 0 0 auto;
    justify-content: center;
    padding-block: 1rem 0.75rem;
  }

  .sheet-grabber {
    width: 2.25rem;
    height: 2px;
    border-radius: 9999px;
    background: color-mix(in srgb, var(--foreground) 50%, transparent);
  }

  /* The phone's resize knobs on an event being created, as the Calendar draws them. */
  .resize-knob {
    width: 2.75rem;
    height: 2.75rem;
    margin: -1.375rem -0.5rem;
  }

  .resize-knob::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 50%;
    width: 0.875rem;
    height: 0.875rem;
    border-radius: 9999px;
    background-color: var(--cal-bg);
    border: 2px solid var(--knob-color);
    transform: translate(-50%, -50%);
  }
</style>
