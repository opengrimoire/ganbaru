<script lang="ts" module>
  import { WELCOME_MIN_CANVAS_W } from "$lib/vault/welcome-canvas";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";

  /** Canvas geometry in logical pixels: a width and a height the room chooses between these bounds. */
  const MIN_CANVAS_W = BUILD_PLATFORM_PROFILE.shell === "mobile" ? WELCOME_MIN_CANVAS_W : 480;
  const MAX_CANVAS_W = 920;
  const MIN_CANVAS_H = 470;
  const MAX_CANVAS_H = 650;
  /** The bezel around the canvas, matching the other welcome scenes (`p-1.5`). */
  const BEZEL = 6;

  export const CHAT_SCENE_MIN_WIDTH = MIN_CANVAS_W + 2 * BEZEL;
  export const CHAT_SCENE_MAX_WIDTH = MAX_CANVAS_W + 2 * BEZEL;
  export const CHAT_SCENE_MIN_HEIGHT = MIN_CANVAS_H + 2 * BEZEL;
  export const CHAT_SCENE_MAX_HEIGHT = MAX_CANVAS_H + 2 * BEZEL;
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Clock3 from "@lucide/svelte/icons/clock-3";
  import Copy from "@lucide/svelte/icons/copy";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import FileText from "@lucide/svelte/icons/file-text";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Hash from "@lucide/svelte/icons/hash";
  import MessageCircle from "@lucide/svelte/icons/message-circle";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import MessageSquareShare from "@lucide/svelte/icons/message-square-share";
  import Mic from "@lucide/svelte/icons/mic";
  import MessagesSquare from "@lucide/svelte/icons/messages-square";
  import PanelBottom from "@lucide/svelte/icons/panel-bottom";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import PanelRight from "@lucide/svelte/icons/panel-right";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import Settings from "@lucide/svelte/icons/settings";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import Smile from "@lucide/svelte/icons/smile";
  import SmilePlus from "@lucide/svelte/icons/smile-plus";
  import UserRound from "@lucide/svelte/icons/user-round";
  import Square from "@lucide/svelte/icons/square";
  import SquareArrowOutUpRight from "@lucide/svelte/icons/square-arrow-out-up-right";
  import X from "@lucide/svelte/icons/x";
  import { chatLayoutDecision, CHAT_REPLY_THREAD_WIDTH_PX } from "$lib/chat/responsive-layout";
  import { REPLY_THREAD_SHEET_PEEK_RATIO } from "$lib/components/chat/timeline/reply-thread-sheet";
  import ChatModelAvatar from "$lib/components/chat/identity/ChatModelAvatar.svelte";
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { COMPACT_IDENTITY_AVATAR_SIZE } from "$lib/icon-sizing";
  import { WELCOME_PLACE_COLORS } from "$lib/vault/welcome-places";
  import WorkspaceBreadcrumbTerminalIcon from "$lib/components/ui/WorkspaceBreadcrumbTerminalIcon.svelte";
  import WelcomeCaret from "$lib/components/vault/welcome/WelcomeCaret.svelte";
  import WelcomeCursor from "$lib/components/vault/welcome/WelcomeCursor.svelte";
  import WelcomeExplorer, { WELCOME_EXPLORER_RAIL_PX, welcomeExplorerWidth, type WelcomeExplorerItem } from "$lib/components/vault/welcome/WelcomeExplorer.svelte";
  import WelcomePhoneBottomBar, { WELCOME_PHONE_BOTTOM_BAR_H } from "$lib/components/vault/welcome/WelcomePhoneBottomBar.svelte";
  import WelcomePhoneDrawers from "$lib/components/vault/welcome/WelcomePhoneDrawers.svelte";
  import WelcomePhoneGroupDialog from "$lib/components/vault/welcome/WelcomePhoneGroupDialog.svelte";
  import WelcomePhoneTabs from "$lib/components/vault/welcome/WelcomePhoneTabs.svelte";
  import WelcomePhoneTopBar from "$lib/components/vault/welcome/WelcomePhoneTopBar.svelte";
  import WelcomeProjectViewCrumb from "$lib/components/vault/welcome/WelcomeProjectViewCrumb.svelte";
  import WelcomeTabMenus from "$lib/components/vault/welcome/WelcomeTabMenus.svelte";
  import WelcomeTitleBar, { WELCOME_TITLE_BAR_PX, type WelcomeTitleTab } from "$lib/components/vault/welcome/WelcomeTitleBar.svelte";
  import { getEventColor } from "$lib/calendar/utils";
  import { formatDateTime, formatList, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { cn } from "$lib/utils";
  import {
    CHAT_BEATS,
    CHAT_CURSOR,
    CHAT_PICK_TARGET,
    CHAT_TOUCH,
    CHAT_SCENE_AGENTS,
    CHAT_SCENE_COMPOSER_TOOLS,
    CHAT_SCENE_MENTIONED,
    CHAT_SCENE_WORKED_SECONDS,
    CHAT_SIDEBAR_CHANNEL_TARGET,
    chatActiveSince,
    chatComposerCaretOn,
    chatComposerDraft,
    chatComposerExpanded,
    chatExplorerExpanded,
    chatMessageIn,
    chatPickerNarrowed,
    chatPickerShown,
    chatReplyIn,
    chatReplyStripShown,
    chatSent,
    chatShimmerPosition,
    chatSidebarShown,
    chatStreamedReply,
    chatThinkingShown,
    chatThreadShown,
    chatTurnLine,
    chatWorking,
    type ChatSceneComposerTool,
  } from "$lib/vault/welcome-chat-scene";
  import {
    CHAT_CHANNEL_TAB_TARGET,
    CHAT_GROUP_LABEL_TARGET,
    CHAT_DESKTOP_TAB_BEATS,
    CHAT_NOTE_TAB_TARGET,
    CHAT_PHONE_TAB_BEATS,
    CHAT_SHEET_HANDLE_TARGET,
    CHAT_SHEET_TARGET,
    chatSheetClosed,
    chatTabGroup,
    chatTabMenu,
    chatTabsShown,
  } from "$lib/vault/welcome-chat-tabs";
  import { welcomeCursorFrame, welcomeCursorHovered, type WelcomeCursorPoint } from "$lib/vault/welcome-cursor";
  import { filmCaretOn, filmPressTransform, filmTap } from "$lib/vault/welcome-film";
  import { WELCOME_NO_HOVER, welcomeHoverAt, welcomeHoverSame } from "$lib/vault/welcome-hover";
  import { WORKSPACE_TAB_GROUP_COLORS } from "$lib/workspace-tabs/model";

  /**
   * One frame of the welcome scene on Chat, drawn with the workspace's own surfaces: the sidebar opens over the Novel
   * project's channels and closes, then in the #general channel Opus is mentioned through the reference picker in a
   * question that is then sent, and the message's reply thread opens beside the channel, over it where both do not fit,
   * or on a phone in a sheet that rises over it, where Opus thinks, reads the chapter, searches the manuscript, and
   * streams its reply under the line that tells its work. The channel's tab and the Characters tab then become a tab group.
   * Every style is a function of `elapsed`, with no CSS transitions.
   */
  let { elapsed, width, height }: { elapsed: number; width: number; height: number } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const theme = getTheme();
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";

  /** The title bar on desktop, or the phone's top bar, tall enough for its context switcher. */
  const TOP_BAR_H = mobileShell ? 48 : WELCOME_TITLE_BAR_PX;
  /** The phone's bottom bar, which desktop does not draw. */
  const BOTTOM_BAR_H = mobileShell ? WELCOME_PHONE_BOTTOM_BAR_H : 0;
  /** The workspace header and the desktop thread header, as `--toolbar-h` sizes them. */
  const HEADER_H = 40;
  /** The title bar's end padding, as the title bar draws it. */
  const TITLE_BAR_END_PX = 6;
  /** The header's identity icons, as the breadcrumb draws them, and the phone header's icons. */
  const IDENTITY_ICON_SIZE = 14;
  const IDENTITY_ICON_STROKE_WIDTH = 1.5;
  const MOBILE_ICON_SIZE = 20;
  const MOBILE_ICON_STROKE_WIDTH = 1.5;
  /** The members trigger icon, as the header draws it. */
  const MEMBERS_ICON_SIZE = mobileShell ? MOBILE_ICON_SIZE : 16;
  /** A message's avatar, a reference picker row's, and a reply strip's, as Chat draws them. */
  const MESSAGE_AVATAR_SIZE = 34;
  const PICKER_AVATAR_SIZE = 28;
  const STRIP_AVATAR_SIZE = 20;
  /** The width the workspace's global actions keep at the top right, as `--chat-global-actions-width` sets it inside a project. */
  const GLOBAL_ACTIONS_REM = 8.5;
  /** A header action button, the gap between header actions, their icons, and the header's end padding beside a thread column. */
  const HEADER_ACTION_REM = 1.75;
  const HEADER_ACTION_GAP_REM = 0.25;
  const HEADER_ACTION_ICON_SIZE = 14;
  const HEADER_ACTION_STROKE_WIDTH = 1.75;
  const HEADER_END_REM = 0.75;
  /** The conversation gutter, and the workspace width at or below which it narrows, as the channel and the thread set them. */
  const GUTTER_REM = 1;
  const GUTTER_NARROW_REM = 0.5;
  const GUTTER_NARROW_MAX_PX = 440;
  /** How far a new message rises into its feed, and the reference picker as it opens, in rem. */
  const MESSAGE_RISE_REM = 0.2;
  const PICKER_RISE_REM = 0.25;

  const canvasW = $derived(width - 2 * BEZEL);
  const canvasH = $derived(height - 2 * BEZEL);

  /** The time and day the scene's messages are sent on, as the feed and the thread show them. */
  const sentAt = new Date();
  const sentTime = $derived(formatDateTime(localization.locale, sentAt, { timeStyle: "short" }));
  const sentDay = $derived(formatDateTime(localization.locale, sentAt, { dateStyle: "full" }));
  const userName = $derived(preferences.profileDisplayName.trim() || t("chat.timeline.you"));
  const projectName = $derived(t("vaultSetup.projects.project"));
  const channelName = $derived(t("vaultSetup.chat.channel"));
  const noteName = $derived(t("vaultSetup.notes.page"));
  /** The sidebar's rows: the project's channels, with the one that is showing. */
  const explorerItems = $derived<readonly WelcomeExplorerItem[]>([
    { key: "general", label: channelName, icon: Hash, selected: true, cursor: CHAT_SIDEBAR_CHANNEL_TARGET },
    { key: "research", label: t("vaultSetup.chat.channels.research"), icon: Hash },
    { key: "cover-art", label: t("vaultSetup.chat.channels.coverArt"), icon: Hash },
  ]);

  /** The tab group the scene ends on, whose color is the first the app offers. */
  const tabGroup = $derived(chatTabGroup(elapsed, mobileShell, t("vaultSetup.chat.tabGroup")));
  const tabGroupColor = $derived(getEventColor(WORKSPACE_TAB_GROUP_COLORS[0], theme.current));
  /** A phone names a group by its tab count until it has a name. */
  const phoneGroupName = $derived(tabGroup.name || t("mobile.tabs.tabCount", tabGroup.members));
  const groupCaretOn = $derived(
    tabGroup.editing && filmCaretOn(elapsed, mobileShell ? CHAT_PHONE_TAB_BEATS.nameEnd : CHAT_DESKTOP_TAB_BEATS.nameEnd),
  );
  const tabMenu = $derived(mobileShell ? null : chatTabMenu(elapsed));
  /** The title bar's tab under the desktop pointer. */
  const tabHovered = $derived(welcomeCursorHovered(CHAT_CURSOR, elapsed));

  /** The title bar's tabs: the Calendar, the Novel project's channel, which is showing, and the Characters note. */
  const titleTabs = $derived<readonly WelcomeTitleTab[]>([
    { place: null, active: false },
    {
      place: channelName,
      active: true,
      cursor: CHAT_CHANNEL_TAB_TARGET,
      group: tabGroup.members > 0 ? { name: tabGroup.name, color: tabGroupColor.bg, start: true, cursor: CHAT_GROUP_LABEL_TARGET } : undefined,
    },
    {
      place: noteName,
      active: false,
      hovered: tabHovered === CHAT_NOTE_TAB_TARGET,
      cursor: CHAT_NOTE_TAB_TARGET,
      group: tabGroup.members > 1 ? { name: tabGroup.name, color: tabGroupColor.bg, start: false } : undefined,
    },
  ]);
  const question = $derived(t("vaultSetup.chat.prompt"));
  const reply = $derived(t("vaultSetup.chat.reply"));
  const chapterPath = $derived(t("vaultSetup.chat.chapterPath"));
  const searchQuery = $derived(t("vaultSetup.chat.searchQuery"));
  const mention = `@${CHAT_SCENE_MENTIONED.name}`;
  /** What the turn's steps did, as the timeline summarizes them once none is active. */
  const workSummary = $derived(formatList(localization.locale, [t("chat.timeline.readFile"), lowercaseInitial(t("chat.timeline.searchedFiles"))]));
  /** The composer's tools, as it draws them. */
  const composerTools: Readonly<Record<ChatSceneComposerTool, { icon: typeof Plus; size: number }>> = {
    attach: { icon: Plus, size: 16 },
    emoji: { icon: Smile, size: 15 },
    schedule: { icon: Clock3, size: 15 },
    dictation: { icon: Mic, size: 15 },
    share: { icon: MessageSquareShare, size: 15 },
  };

  const draft = $derived(chatComposerDraft(elapsed, question));
  const draftEmpty = $derived(draft.query.length === 0 && !draft.mention && draft.text.length === 0);
  const caretOn = $derived(chatComposerCaretOn(elapsed));
  const sent = $derived(chatSent(elapsed));
  const working = $derived(chatWorking(elapsed));
  const pickerShown = $derived(chatPickerShown(elapsed));
  const narrowed = $derived(chatPickerNarrowed(elapsed));
  const messageIn = $derived(chatMessageIn(elapsed));
  const threadShown = $derived(chatThreadShown(elapsed));
  /** How far the phone's thread sheet is up: it rises as the thread opens, and is dragged down before the tabs show. */
  const sheetShown = $derived(threadShown * (1 - chatSheetClosed(elapsed)));
  const replyIn = $derived(chatReplyIn(elapsed));
  const stripShown = $derived(chatReplyStripShown(elapsed));
  const thinking = $derived(chatThinkingShown(elapsed));
  /** The line that tells the turn's work, with the icon of its current step, or of its first once none is active. */
  const turnLine = $derived.by(() => {
    switch (chatTurnLine(elapsed)) {
      case null: return null;
      case "read": return { icon: FileText, text: t("chat.timeline.readingPath", chapterPath), active: true };
      case "search": return { icon: Search, text: t("chat.timeline.searchingFor", searchQuery), active: true };
      case "summary": return { icon: FileText, text: workSummary, active: false };
      case "worked": return {
        icon: FileText,
        text: t("chat.timeline.workedFor", t("chat.timeline.seconds", formatNumber(localization.locale, CHAT_SCENE_WORKED_SECONDS))),
        active: false,
      };
    }
  });
  const streamed = $derived(chatStreamedReply(elapsed, reply));
  const shimmer = $derived(chatShimmerPosition(elapsed, chatActiveSince(elapsed)));
  const sendPress = $derived(filmTap(elapsed, CHAT_BEATS.sendTap));
  const channelPress = $derived(mobileShell ? filmTap(elapsed, CHAT_BEATS.sidebarClose) : 0);
  /** A phone taps Opus in the picker; the desktop accepts it with Enter, so nothing presses there. */
  const pickPress = $derived(mobileShell ? filmTap(elapsed, CHAT_BEATS.pick) : 0);
  /** How far the phone composer has grown from its one row; the desktop composer always shows in full. */
  const composerExpanded = $derived(mobileShell ? chatComposerExpanded(elapsed) : 1);
  /** The gap the phone thread sheet leaves above it at its tallest, as the sheet's track sets it. */
  const SHEET_TOP_REM = 0.5;

  /** Where the reply thread opens, as the workspace decides for a canvas this size: beside the channel or over it. */
  const threadPresentation = $derived(
    chatLayoutDecision({
      containerWidth: mobileShell ? canvasW : canvasW - WELCOME_EXPLORER_RAIL_PX,
      containerHeight: canvasH - TOP_BAR_H - BOTTOM_BAR_H,
      fontScale: 1,
      railOpen: false,
      inspectorOpen: false,
      inspectorWidth: 0,
      replyThreadOpen: true,
    }).replyThreadPresentation,
  );
  const threadColumn = $derived(!mobileShell && threadPresentation === "column");
  /** The thread column's width as it opens, and the channel's, which gives up that room. */
  const threadColumnW = $derived(threadColumn ? CHAT_REPLY_THREAD_WIDTH_PX * threadShown : 0);
  /** How far the sidebar has opened: on desktop from its rail beside the channel, on a phone from beside the page. */
  const explorerExpanded = $derived(chatExplorerExpanded(elapsed));
  const mainW = $derived(canvasW - (mobileShell ? 0 : welcomeExplorerWidth(canvasW, explorerExpanded)) - threadColumnW);
  /**
   * How far the global actions reach in from the right, growing by the thread's new tab action as it opens. The channel
   * header keeps its folder and members clear of them, and the members slide left as the thread column takes the room.
   */
  const globalActionsRem = $derived(GLOBAL_ACTIONS_REM + (HEADER_ACTION_REM + HEADER_ACTION_GAP_REM) * threadShown);
  const gutterRem = $derived(canvasW <= GUTTER_NARROW_MAX_PX ? GUTTER_NARROW_REM : GUTTER_REM);

  /** The picker's agents, narrowed by the typed query, which leaves out the person and the working folder that follow them. */
  const pickerAgents = $derived(narrowed ? [CHAT_SCENE_MENTIONED] : CHAT_SCENE_AGENTS);

  /** Whether the desktop pointer has left the canvas, where it hovers the named parts under it. A phone's touch hovers nothing. */
  const cursorAway = $derived(welcomeCursorFrame(CHAT_CURSOR, elapsed).away);
  let cursorPoint = $state<WelcomeCursorPoint | null>(null);
  let hover = $state<readonly string[]>(WELCOME_NO_HOVER);
  let canvas = $state<HTMLDivElement>();

  /** Follow the desktop pointer as it moves and as the scene changes under it. */
  $effect(() => {
    void elapsed;
    const next = mobileShell || cursorAway || !canvas ? WELCOME_NO_HOVER : welcomeHoverAt(canvas, canvasW, cursorPoint);
    if (!welcomeHoverSame(next, untrack(() => hover))) hover = next;
  });

  /** Where the title bar's tabs start and center, in logical pixels, which place the menus they open. */
  let tabPlaces = $state({ group: { start: 0, center: 0 }, channel: { start: 0, center: 0 }, note: { start: 0, center: 0 } });
  /** A menu opens where the pointer clicks, and the group editor below the title bar. */
  const TAB_MENU_TOP = { menu: TOP_BAR_H / 2, editor: TOP_BAR_H + 8 } as const;
  /** The group's label, which moves the tabs after it as it appears and takes its name. */
  const groupLabel = $derived(tabGroup.members > 0 ? tabGroup.name : null);

  $effect(() => {
    void groupLabel;
    if (mobileShell || !canvas) return;
    const root = canvas;
    const canvasRect = root.getBoundingClientRect();
    if (canvasRect.width === 0) return;
    const scale = canvasW / canvasRect.width;
    const place = (name: string) => {
      const rect = root.querySelector(`[data-cursor="${name}"]`)?.getBoundingClientRect();
      if (!rect) return { start: 0, center: 0 };
      const start = (rect.left - canvasRect.left) * scale;
      return { start, center: start + (rect.width * scale) / 2 };
    };
    tabPlaces = { group: place(CHAT_GROUP_LABEL_TARGET), channel: place(CHAT_CHANNEL_TAB_TARGET), note: place(CHAT_NOTE_TAB_TARGET) };
  });

  /** Whether the part named `name` is under the desktop pointer. */
  function hovered(name: string): boolean {
    return hover.includes(name);
  }

  /** The picker row that is highlighted: the one under the pointer, or the first, as the picker starts. */
  const highlightedPick = $derived(
    [...pickerAgents.map((agent) => agent.key), ...(narrowed ? [] : ["self", "folder"])].find((key) => hovered(`pick:${key}`)) ?? pickerAgents[0].key,
  );

  /** `value` with its first letter in lowercase, as a label that continues a list reads. */
  function lowercaseInitial(value: string): string {
    const [first = "", ...rest] = [...value];
    return `${first.toLocaleLowerCase(localization.locale)}${rest.join("")}`;
  }

  /** Something rising into its place as far as `progress` says. */
  function riseStyle(progress: number, rise = MESSAGE_RISE_REM): string | undefined {
    if (progress >= 1) return undefined;
    return `opacity: ${progress}; transform: translateY(${rise * (1 - progress)}rem);`;
  }

  /** A press on a control, or a slight lift while the pointer is over it. */
  function pressStyle(press: number, lifted: boolean): string | undefined {
    if (press > 0) return `transform: ${filmPressTransform(press)};`;
    return lifted ? "transform: scale(1.04);" : undefined;
  }

  /** The shimmer an active line sweeps across its text. */
  const shimmerStyle = $derived(`background-position: ${shimmer}% 0;`);
</script>

<!-- The channel's members: a person with how many are in it. -->
{#snippet membersIcon()}
  <span class="members-icon">
    <UserRound size={MEMBERS_ICON_SIZE} strokeWidth={1.5} />
    <span class="members-count tabular-nums">{formatNumber(localization.locale, CHAT_SCENE_AGENTS.length + 1)}</span>
  </span>
{/snippet}

<!-- The actions a desktop message shows while the pointer is over it. -->
{#snippet messageActions(name: string)}
  <span class="message-actions surface-floating">
    <span class={cn("message-action", hovered(`${name}:react`) && "hovered")} data-scene-hover={`${name}:react`}><SmilePlus size={14} /></span>
    <span class={cn("message-action", hovered(`${name}:copy`) && "hovered")} data-scene-hover={`${name}:copy`}><Copy size={13} /></span>
    <span class={cn("message-action", hovered(`${name}:more`) && "hovered")} data-scene-hover={`${name}:more`}><EllipsisVertical size={14} /></span>
  </span>
{/snippet}

<!-- The sent message, with its mention of Opus, and in the channel its reply strip once Opus replies. -->
{#snippet message(inChannel: boolean)}
  {@const name = inChannel ? "channel-message" : "thread-message"}
  <div class="message-row" style={inChannel ? riseStyle(messageIn) : undefined} data-scene-hover={name}>
    <LocalPersonAvatar size={MESSAGE_AVATAR_SIZE} />
    <div class="message-body">
      {#if hovered(name)}{@render messageActions(name)}{/if}
      <header><strong>{userName}</strong><time>{sentTime}</time></header>
      <div class="message-copy"><span class="mention">{mention}</span> {question}</div>
      {#if inChannel && stripShown}
        <span class={cn("reply-strip", hovered("strip") && "hovered")} data-scene-hover="strip">
          <span class="reply-avatars"><ChatModelAvatar familyId={CHAT_SCENE_MENTIONED.familyId} label={CHAT_SCENE_MENTIONED.name} size={STRIP_AVATAR_SIZE} /></span>
          <MessageCircle size={13} />
          <span>{t("chat.organization.replies", 1)}</span>
        </span>
      {/if}
    </div>
  </div>
{/snippet}

<!-- A composer's footer: its tools, and Send, or a voice message while the composer is empty. -->
{#snippet footer(prefix: string, inThread: boolean, hasContent: boolean, press: number)}
  <div class="composer-footer">
    <div class="composer-tools">
      {#each CHAT_SCENE_COMPOSER_TOOLS as tool (tool)}
        {#if inThread || tool !== "share"}
          {@const { icon: Icon, size } = composerTools[tool]}
          <span class={cn("tool-button", hovered(`${prefix}:${tool}`) && "hovered")} data-scene-hover={`${prefix}:${tool}`}><Icon {size} /></span>
        {/if}
      {/each}
    </div>
    <span
      class="send-button"
      data-cursor={inThread ? undefined : "chat-send"}
      data-scene-hover={`${prefix}:send`}
      style={pressStyle(press, hovered(`${prefix}:send`))}
    >
      {#if hasContent}<ArrowUp size={16} />{:else}<AudioLines size={16} />{/if}
    </span>
  </div>
{/snippet}

<!-- The reply thread: its tab, which a phone leaves out, the message it answers, Opus's turn, and its own composer. -->
{#snippet thread(reserveGlobalActions: boolean)}
  <div class={cn("reply-thread-panel", !mobileShell && "compact-icons")} data-cursor="chat-thread">
    {#if !mobileShell}
    <div class="thread-header" style:height={`${HEADER_H}px`} style:padding-right={reserveGlobalActions ? `${GLOBAL_ACTIONS_REM}rem` : undefined}>
      <span class={cn("thread-tab-shell", hovered("thread-tab") && "show-close")} data-scene-hover="thread-tab">
        <span class="thread-tab"><MessagesSquare size={13} /><strong>{t("chat.organization.thread")}</strong></span>
        <span class="tab-close"><X size={11} /></span>
      </span>
    </div>
    {/if}
    <div class="flex min-h-0 flex-1 flex-col justify-end overflow-hidden">
      <div class="thread-scroll">
        <div class="date-divider"><span>{sentDay}</span></div>
        {@render message(false)}
        {#if replyIn > 0}
          <div class="turn-row" style={riseStyle(replyIn)} data-scene-hover="turn">
            <ChatModelAvatar familyId={CHAT_SCENE_MENTIONED.familyId} label={CHAT_SCENE_MENTIONED.name} size={MESSAGE_AVATAR_SIZE} />
            <div class="turn-content">
              <div class="turn-header"><strong>{CHAT_SCENE_MENTIONED.name}</strong><span>{sentTime}</span></div>
              {#if !working && hovered("turn")}{@render messageActions("turn")}{/if}
              {#if thinking}
                <span class="process-line active"><span class="process-label"><span class="process-text" style={shimmerStyle}>{t("chat.timeline.thinking")}</span></span></span>
              {:else if turnLine}
                {@const LineIcon = turnLine.icon}
                <!-- The work so far, in the one line that unfolds into its steps. -->
                <span class={cn("process-line", turnLine.active && "active", hovered("work") && "hovered")} data-scene-hover="work">
                  <LineIcon size={15} />
                  <span class="process-label">
                    <span class="process-text" style={turnLine.active ? shimmerStyle : undefined}>{turnLine.text}</span>
                    <ChevronRight size={14} />
                  </span>
                </span>
                {#if streamed.length > 0}<div class="turn-copy mt-1.5">{streamed}</div>{/if}
              {/if}
            </div>
          </div>
        {/if}
        {#if working}
          <div class="turn-stop">
            <span class={cn("stop-work", mobileShell && "touch", hovered("stop") && "hovered")} data-scene-hover="stop"><Square size={12} />{t("chat.runs.stopWorking")}</span>
          </div>
        {/if}
      </div>
    </div>
    <div class="thread-composer">
      <div class={cn("organizational-composer", mobileShell && "collapsible")} style:--expand={mobileShell ? 0 : undefined}>
        <div class="editor-frame">
          <div class="organizational-editor empty" data-placeholder={t("chat.organization.messageChannel")}></div>
        </div>
        {@render footer("thread", true, false, 0)}
      </div>
    </div>
  </div>
{/snippet}

<!-- The phone's sidebar, beside the page until a swipe brings it in. -->
{#snippet phoneSidebar()}
  <WelcomeExplorer
    items={explorerItems.map((item) => ({ ...item, pressed: item.selected && channelPress > 0 }))}
    searchLabel={t("chat.channels.search")}
    heading={t("chat.channels.defaultSection")}
    emptySections={[{ key: "direct", label: t("collaboration.privateChat.section") }]}
    searchHeight={TOP_BAR_H}
  />
{/snippet}

<!-- The phone's tabs, under the other side of the page. -->
{#snippet phoneTabs()}
  <WelcomePhoneTabs
    {elapsed}
    headerHeight={TOP_BAR_H}
    channel={`#${channelName}`}
    note={noteName}
    channelPage={workspace}
    pageWidth={canvasW}
    pageHeight={canvasH - TOP_BAR_H - BOTTOM_BAR_H}
    group={tabGroup.members > 0 ? { title: phoneGroupName, color: tabGroupColor.bg } : null}
  />
{/snippet}

<!-- The Chat view: the channel under its header, and the reply thread beside it where there is room. -->
{#snippet workspace()}
  <div class="relative flex min-h-0 flex-1">
    {#if !mobileShell}
      <WelcomeExplorer
        items={explorerItems}
        searchLabel={t("chat.channels.search")}
        heading={t("chat.channels.defaultSection")}
        emptySections={[{ key: "direct", label: t("collaboration.privateChat.section") }]}
        canvasWidth={canvasW}
        expanded={explorerExpanded}
        {hovered}
      />
    {/if}
    <div data-cursor="chat-panel" class="flex min-w-0 shrink-0 flex-col" style:width={`${mainW}px`}>
      <!-- The workspace header over the channel: where the channel is, then the folder and the members, clear of the global actions. -->
      <div
        class={cn("flex shrink-0 items-center", mobileShell ? "px-(--mobile-chrome-inset)" : "gap-1 px-3")}
        style:height={`${HEADER_H}px`}
        style:padding-right={mobileShell ? undefined : `max(${HEADER_END_REM}rem, calc(${globalActionsRem}rem - ${threadColumnW}px))`}
      >
        {#if mobileShell}
          <span class="flex h-12 w-(--mobile-chrome-column) shrink-0 items-center justify-center text-foreground">
            <PanelLeft size={MOBILE_ICON_SIZE} strokeWidth={MOBILE_ICON_STROKE_WIDTH} />
          </span>
          <span class="flex h-12 w-(--mobile-chrome-column) shrink-0 items-center justify-center text-foreground">
            <MessageSquare size={MOBILE_ICON_SIZE} strokeWidth={MOBILE_ICON_STROKE_WIDTH} />
          </span>
          <span class="min-w-0 flex-1"></span>
          <span class="members mobile">{@render membersIcon()}</span>
        {:else}
          <span class="flex h-7 min-w-0 items-center gap-0.5 overflow-hidden text-identity font-medium">
            <span class={cn("flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5", hovered("crumb:group") && "bg-accent")} data-scene-hover="crumb:group">
              <ProjectAvatar place={{ name: t("vaultSetup.film.personalGroup"), color: WELCOME_PLACE_COLORS.personal }} size={COMPACT_IDENTITY_AVATAR_SIZE} class="shrink-0" />
              <span class="truncate">{t("vaultSetup.film.personalGroup")}</span>
            </span>
            <span class="shrink-0 px-0.5 font-semibold text-muted-foreground">/</span>
            <span class={cn("flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5", hovered("crumb:project") && "bg-accent")} data-scene-hover="crumb:project">
              <ProjectAvatar place={{ name: projectName, color: WELCOME_PLACE_COLORS.novel }} size={COMPACT_IDENTITY_AVATAR_SIZE} class="shrink-0" />
              <span class="truncate">{projectName}</span>
            </span>
            <WelcomeProjectViewCrumb view="chat" />
            <span class="shrink-0 px-0.5 font-semibold text-muted-foreground">/</span>
            <span class={cn("flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5", hovered("crumb:channel") && "bg-accent")} data-scene-hover="crumb:channel">
              <Hash size={IDENTITY_ICON_SIZE} strokeWidth={IDENTITY_ICON_STROKE_WIDTH} class="shrink-0" />
              <span class="truncate">{channelName}</span>
              <WorkspaceBreadcrumbTerminalIcon kind="chevron" context="chat" class="shrink-0 text-muted-foreground" />
            </span>
          </span>
          <span class={cn("header-button", hovered("crumb:new") && "hovered")} data-scene-hover="crumb:new"><WorkspaceBreadcrumbTerminalIcon kind="plus" /></span>
          <span class="flex-1"></span>
          <span class={cn("header-button", hovered("folder") && "hovered")} data-scene-hover="folder"><FolderOpen size={HEADER_ACTION_ICON_SIZE} /></span>
          <span class={cn("members h-7 rounded-md", hovered("members") && "hovered")} data-scene-hover="members">
            {@render membersIcon()}
          </span>
        {/if}
      </div>

      <div class="relative min-h-0 flex-1">
        <!-- The channel: its feed, and its composer docked under it. -->
        <div class="absolute inset-0 flex flex-col" style:opacity={threadColumn || mobileShell ? undefined : 1 - threadShown}>
          <div class="flex min-h-0 flex-1 flex-col justify-end overflow-hidden">
            <div class="feed-canvas">
              {#if sent}
                <div class="divider first-date" style={riseStyle(messageIn)}><span>{sentDay}</span></div>
                {@render message(true)}
              {/if}
            </div>
          </div>

          <div class="channel-composer-dock">
            <div class="relative w-full">
              <div class={cn("organizational-composer", mobileShell && "collapsible")} style:--expand={mobileShell ? composerExpanded : undefined}>
                <div class="editor-frame" data-cursor="chat-editor">
                  <div class={cn("organizational-editor", draftEmpty && "empty")} data-placeholder={t("chat.organization.messageChannel")}>
                    {#if draft.mention}<span class="reference-atom">{mention}</span>{" "}{draft.text}{:else}{draft.query}{/if}{#if caretOn}<WelcomeCaret />{/if}
                  </div>
                </div>

                {#if pickerShown > 0}
                  <!-- The reference picker, open over the feed with what an at sign can mention. -->
                  <div data-scene-cover class="reference-picker surface-floating" style={riseStyle(pickerShown, PICKER_RISE_REM)}>
                    <div class="surface-floating-body">
                      <div class="picker-group menu-label">{t("chat.organization.channelParticipants")}</div>
                      {#each pickerAgents as agent (agent.key)}
                        <span
                          data-cursor={agent.key === CHAT_SCENE_MENTIONED.key ? CHAT_PICK_TARGET : undefined}
                          class="menu-item"
                          data-highlighted={highlightedPick === agent.key ? "" : undefined}
                          data-scene-hover={`pick:${agent.key}`}
                          style={agent.key === CHAT_SCENE_MENTIONED.key && pickPress > 0 ? `transform: ${filmPressTransform(pickPress)};` : undefined}
                        >
                          <span class="candidate-icon"><ChatModelAvatar familyId={agent.familyId} label={agent.name} size={PICKER_AVATAR_SIZE} /></span>
                          <span class="candidate-copy"><strong>{agent.name}</strong><small>{t("chat.organization.aiAgent")}</small></span>
                        </span>
                      {/each}
                      {#if !narrowed}
                        <div class="picker-group menu-label">{t("chat.organization.people")}</div>
                        <span class="menu-item" data-highlighted={highlightedPick === "self" ? "" : undefined} data-scene-hover="pick:self">
                          <span class="candidate-icon"><LocalPersonAvatar size={PICKER_AVATAR_SIZE} /></span>
                          <span class="candidate-copy"><strong>{userName}</strong><small>{t("chat.organization.you")}</small></span>
                        </span>
                        <div class="picker-group menu-label">{t("chat.organization.projectFolders")}</div>
                        <span class="menu-item" data-highlighted={highlightedPick === "folder" ? "" : undefined} data-scene-hover="pick:folder">
                          <span class="candidate-icon"><Folder size={15} /></span>
                          <span class="candidate-copy"><strong>{projectName}</strong><small>{t("chat.organization.folderReference")}</small></span>
                        </span>
                      {/if}
                    </div>
                  </div>
                {/if}

                {@render footer("channel", false, !draftEmpty, sendPress)}
              </div>
            </div>
          </div>
        </div>

        {#if !mobileShell && !threadColumn && threadShown > 0}
          <!-- The reply thread over the channel, where there is no room for both. -->
          <div class="absolute inset-0 flex" style={riseStyle(threadShown)}>{@render thread(false)}</div>
        {/if}
      </div>
    </div>

    {#if threadColumnW > 0}
      <!-- The reply thread beside the channel, from the top of the header row, behind a separator of the same height. -->
      <div class="relative min-w-0 overflow-hidden" style:width={`${threadColumnW}px`}>
        <span class="thread-separator"></span>
        <div class="flex h-full" style:width={`${CHAT_REPLY_THREAD_WIDTH_PX}px`}>{@render thread(true)}</div>
      </div>
    {/if}

    {#if !mobileShell}
      <!-- The workspace's global actions, at the top right over whichever header is there; an open thread adds its new tab action. -->
      <span class="global-actions" style:height={`${HEADER_H}px`} style:min-width={`${GLOBAL_ACTIONS_REM}rem`}>
        <span class={cn("header-button", hovered("action:bottom") && "hovered")} data-scene-hover="action:bottom"><PanelBottom size={HEADER_ACTION_ICON_SIZE} strokeWidth={HEADER_ACTION_STROKE_WIDTH} /></span>
        <span class={cn("header-button", hovered("action:inspector") && "hovered")} data-scene-hover="action:inspector"><PanelRight size={HEADER_ACTION_ICON_SIZE} strokeWidth={HEADER_ACTION_STROKE_WIDTH} /></span>
        {#if threadShown > 0}
          <span
            class={cn("header-button overflow-hidden", hovered("action:new-tab") && "hovered")}
            data-scene-hover="action:new-tab"
            style:width={`${HEADER_ACTION_REM * threadShown}rem`}
            style:margin-inline-start={`${-HEADER_ACTION_GAP_REM * (1 - threadShown)}rem`}
            style:opacity={threadShown}
          ><SquareArrowOutUpRight size={HEADER_ACTION_ICON_SIZE} strokeWidth={HEADER_ACTION_STROKE_WIDTH} /></span>
        {/if}
        <span class={cn("header-button", hovered("action:settings") && "hovered")} data-scene-hover="action:settings"><Settings2 size={HEADER_ACTION_ICON_SIZE} strokeWidth={HEADER_ACTION_STROKE_WIDTH} /></span>
        <span class={cn("header-button", hovered("action:project-content") && "hovered")} data-scene-hover="action:project-content"><Settings size={HEADER_ACTION_ICON_SIZE} strokeWidth={HEADER_ACTION_STROKE_WIDTH} /></span>
      </span>
    {/if}
  </div>
{/snippet}

<div class="rounded-3xl bg-foreground/6 p-1.5">
  <div
    bind:this={canvas}
    class="chat-scene relative flex flex-col overflow-hidden rounded-2xl bg-(--cal-bg) text-foreground"
    style:width={`${canvasW}px`}
    style:height={`${canvasH}px`}
    style:--gutter={`${gutterRem}rem`}
  >
    {#if mobileShell}
      <!-- The phone's page over its sidebar and its tabs, which swipes uncover, and its bottom bar in the Projects section. -->
      <WelcomePhoneDrawers sidebar={phoneSidebar} sidebarShown={chatSidebarShown(elapsed)} tabs={phoneTabs} tabsShown={chatTabsShown(elapsed)}>
        <WelcomePhoneTopBar height={TOP_BAR_H} place={`#${channelName}`} tabCount={titleTabs.length} />
        {@render workspace()}
      </WelcomePhoneDrawers>
      <WelcomePhoneBottomBar current="projects" />
    {:else}
      <!-- The title bar's tabs, with the project's Chat showing, and its utilities, over the sidebar and the channel. -->
      <WelcomeTitleBar height={TOP_BAR_H} endPadding={TITLE_BAR_END_PX} tabs={titleTabs} />
      {@render workspace()}
      <WelcomeTabMenus
        canvasWidth={canvasW}
        top={TAB_MENU_TOP}
        menu={tabMenu && { left: tabPlaces[tabMenu.tab].center, grouping: tabMenu.tab === "channel" ? "new" : "join", groups: tabMenu.groups }}
        editor={tabGroup.editing ? { left: tabPlaces.group.start } : null}
        groupName={tabGroup.name}
        caretOn={groupCaretOn}
        {hovered}
      />
    {/if}

    {#if mobileShell && threadShown > 0}
      <!-- The reply thread in a sheet that rises nearly full over the dimmed channel, as a phone opens it. -->
      <div class={cn("surface-backdrop absolute inset-0 z-40", sheetShown === 0 && "invisible")} style:opacity={sheetShown}></div>
      <div class={cn("absolute inset-x-0 bottom-0 z-40", sheetShown === 0 && "invisible")} style:top={`${SHEET_TOP_REM}rem`}>
        <div
          data-cursor={CHAT_SHEET_TARGET}
          class="thread-sheet rounded-t-sheet"
          style:height={`${REPLY_THREAD_SHEET_PEEK_RATIO * 100}%`}
          style:transform={sheetShown < 1 ? `translateY(${(1 - sheetShown) * 100}%)` : undefined}
        >
          <div class="sheet-handle" data-cursor={CHAT_SHEET_HANDLE_TARGET}><span class="sheet-grabber"></span><span class="sheet-title">{t("chat.organization.thread")}</span></div>
          <div class="flex min-h-0 flex-1">{@render thread(false)}</div>
        </div>
      </div>
    {/if}

    {#if mobileShell && tabGroup.editing}
      <WelcomePhoneGroupDialog name={phoneGroupName} caretOn={groupCaretOn} press={filmTap(elapsed, CHAT_PHONE_TAB_BEATS.done)} />
    {/if}

    <WelcomeCursor
      script={mobileShell ? CHAT_TOUCH : CHAT_CURSOR}
      {elapsed}
      width={canvasW}
      kind={mobileShell ? "touch" : "pointer"}
      bind:position={cursorPoint}
    />
  </div>
</div>

<style>
  .members { display: flex; flex: 0 0 auto; align-items: center; justify-content: center; min-width: 1.75rem; padding-inline: 0.25rem; color: var(--foreground); }
  .members.hovered { background-color: var(--accent); }
  .members-icon { display: flex; align-items: flex-end; }
  .members-count { margin-inline-start: 0.0625rem; margin-block-end: -0.1875rem; font-size: 0.625rem; font-weight: 600; line-height: 1; }
  .members.mobile { width: var(--mobile-chrome-column); height: 3rem; }
  .members.mobile .members-count { font-size: 0.6875rem; }
  .header-button { display: flex; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; align-items: center; justify-content: center; border-radius: 0.375rem; color: var(--foreground); }
  .header-button.hovered { background-color: var(--accent); }
  .global-actions { position: absolute; top: 0; right: 0; z-index: 5; display: flex; align-items: center; justify-content: flex-end; gap: 0.25rem; background: var(--cal-bg); padding-right: 0.75rem; }

  /* The channel feed, its introduction, and its date divider, as the channel draws them. */
  .feed-canvas { width: calc(100% - 2 * var(--gutter)); min-height: 100%; flex-shrink: 0; margin-inline: auto; padding-bottom: 1rem; }
  .divider, .date-divider { display: flex; align-items: center; gap: 0.5rem; color: var(--muted-foreground); font-size: 0.65rem; }
  .divider::before, .divider::after, .date-divider::before, .date-divider::after { height: 1px; flex: 1; background: var(--border); content: ""; }
  .divider.first-date { margin-block: 1.2rem 0.75rem; }
  .date-divider { margin: 0.75rem 0; }

  /* A message as an organizational message draws it, with its mention and reply strip. */
  .message-row { display: grid; grid-template-columns: 34px minmax(0, 1fr); gap: 0.65rem; padding-block: 0.45rem; }
  .message-body { position: relative; min-width: 0; transform: translateY(-4px); }
  .message-actions { position: absolute; top: 1.3rem; right: 0; z-index: 2; display: flex; align-items: center; overflow: hidden; transform: translateY(-100%); }
  .message-action { display: inline-grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; color: var(--muted-foreground); }
  .message-action.hovered { background: var(--accent); color: var(--foreground); }
  .message-body header { display: flex; min-height: 1.3rem; align-items: baseline; gap: 0.4rem; }
  .message-body header strong { font-size: 0.875rem; }
  .message-body header time { color: var(--muted-foreground); font-size: 0.6875rem; }
  .message-copy { white-space: pre-wrap; overflow-wrap: anywhere; color: var(--foreground); font-size: 0.875rem; line-height: 1.3125rem; }
  .mention { border-radius: 0.28rem; background: color-mix(in srgb, var(--primary) 14%, transparent); padding: 0.05em 0.22em; color: color-mix(in srgb, var(--primary) 76%, var(--foreground)); font-weight: 650; box-decoration-break: clone; -webkit-box-decoration-break: clone; }
  .reply-strip { display: flex; width: 100%; min-height: 2rem; align-items: center; gap: 0.4rem; margin-top: 0.35rem; border-radius: 0.4rem; color: color-mix(in srgb, var(--primary) 70%, var(--foreground)); font-size: 0.68rem; }
  .reply-strip.hovered { background: color-mix(in srgb, var(--accent) 45%, transparent); }
  .reply-avatars { display: flex; align-items: center; gap: 0.25rem; padding-left: 0.2rem; --chat-participant-avatar-radius: 0.2rem; }

  /* The composer and its reference picker, as the organizational composer draws them. */
  .channel-composer-dock { display: flex; flex: 0 0 auto; justify-content: center; padding: 0.5rem var(--gutter) 0.75rem; background: linear-gradient(to bottom, transparent, var(--cal-bg) 18%); }
  .organizational-composer { position: relative; width: 100%; border: 1px solid color-mix(in srgb, var(--border) 88%, transparent); border-radius: 1.3rem; background: var(--card); box-shadow: 0 8px 22px -18px rgb(0 0 0 / 0.24), 0 1px 4px -3px rgb(0 0 0 / 0.16); }
  .editor-frame { position: relative; padding: 1rem 1.25rem 0; }
  .organizational-editor { position: relative; min-height: 1.3125rem; white-space: pre-wrap; overflow-wrap: anywhere; color: var(--foreground); font-size: 0.875rem; line-height: 1.3125rem; }
  .organizational-editor.empty::before { position: absolute; inset-inline: 0; pointer-events: none; content: attr(data-placeholder); color: color-mix(in srgb, var(--muted-foreground) 52%, transparent); }
  .reference-atom { display: inline-block; border-radius: 0.3rem; background: color-mix(in srgb, var(--primary) 13%, transparent); padding-inline: 0.12rem; color: color-mix(in srgb, var(--primary) 78%, var(--foreground)); }
  .reference-picker { position: absolute; inset-inline: 0; bottom: calc(100% + 4px); z-index: 45; display: flex; max-height: 22rem; flex-direction: column; overflow: hidden; }
  .picker-group { background: var(--popover); }
  .menu-item { position: relative; }
  .candidate-icon { display: grid; width: 2rem; flex: 0 0 auto; place-items: center; color: var(--muted-foreground); }
  .candidate-copy { display: grid; min-width: 0; flex: 1 1 0%; }
  .candidate-copy strong, .candidate-copy small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .candidate-copy strong { font-weight: 500; }
  .candidate-copy small { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); }
  .composer-footer { display: flex; min-height: 2.6rem; align-items: center; justify-content: space-between; gap: 0.5rem; padding: 0 0.75rem 0.5rem; }
  .composer-tools { display: flex; min-width: 0; align-items: center; gap: 0.3rem; overflow: hidden; }
  .tool-button { display: grid; width: 1.9rem; height: 1.9rem; flex: 0 0 auto; place-items: center; border-radius: 0.5rem; color: var(--muted-foreground); }
  .tool-button.hovered { background: var(--accent); color: var(--foreground); }
  .send-button { position: relative; display: grid; width: 1.9rem; height: 1.9rem; flex: 0 0 auto; place-items: center; border-radius: 999px; background: color-mix(in srgb, var(--primary) 92%, transparent); color: var(--primary-foreground); box-shadow: 0 2px 7px color-mix(in srgb, var(--primary) 22%, transparent); }

  /*
   * The phone composer rests as one row, with its first tool and Send at the ends of a pill, and grows by `--expand` into
   * its full height as its other tools fade in, as the collapsible composer frame draws it with touch-sized controls.
   */
  .collapsible { --control: 2.75rem; --send-visual: 2.35rem; --row: calc(var(--control) + 0.5rem); --line: 1.3125rem; border-radius: calc(var(--row) / 2 + 1px); background: var(--cal-bg); box-shadow: 0 2px 14px -4px rgb(0 0 0 / 0.14); }
  .collapsible .tool-button, .collapsible .send-button { width: var(--control); height: var(--control); }
  .collapsible .tool-button, .collapsible .send-button { padding: calc((var(--control) - var(--send-visual)) / 2); background-clip: content-box; }
  .collapsible .tool-button { border-radius: 999px; background-color: color-mix(in srgb, var(--foreground) 7%, transparent); color: var(--foreground); }
  .collapsible .send-button { box-shadow: none; filter: drop-shadow(0 2px 4px color-mix(in srgb, var(--primary) 22%, transparent)); }
  .collapsible .editor-frame { padding-block: calc((var(--row) - var(--line)) / 2 * (1 - var(--expand)) + 1rem * var(--expand)) calc((var(--row) - var(--line)) / 2 * (1 - var(--expand))); padding-inline: calc((var(--row) + 0.25rem) * (1 - var(--expand)) + 1.25rem * var(--expand)); }
  .collapsible .organizational-editor.empty::before { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .collapsible .composer-footer { position: relative; min-height: var(--row); margin-top: calc(-1 * var(--row) * (1 - var(--expand))); padding: calc(0.25rem + 0.25rem * var(--expand)) 0.25rem 0.25rem; }
  .collapsible .composer-tools > :not(:first-child) { opacity: var(--expand); }

  /* The reply thread, as its panel draws it. */
  .reply-thread-panel { display: flex; width: 100%; height: 100%; min-height: 0; flex-direction: column; background: var(--cal-bg); }
  .reply-thread-panel.compact-icons :global(svg.lucide) { stroke-width: var(--icon-stroke-width-compact); }
  .thread-header { display: flex; flex: 0 0 auto; align-items: center; gap: 0.2rem; padding-inline: 0.45rem; }
  .thread-tab-shell { display: flex; width: 9.5rem; min-width: 3.75rem; height: 2rem; flex: 0 1 9.5rem; align-items: stretch; overflow: hidden; border-radius: 0.55rem; background: var(--accent); color: var(--foreground); }
  .thread-tab { display: flex; min-width: 0; flex: 1 1 auto; align-items: center; gap: 0.4rem; overflow: hidden; padding: 0.3rem 0.2rem 0.3rem 0.65rem; }
  .thread-tab :global(svg) { flex: 0 0 auto; }
  .thread-tab strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 0.733333rem; font-weight: 500; }
  .tab-close { display: grid; width: 1.5rem; flex: 0 0 auto; place-items: center; border-radius: 0.3rem; opacity: 0; }
  .thread-tab-shell.show-close .tab-close { opacity: 1; }
  .thread-scroll { min-height: 100%; flex-shrink: 0; padding: 0.4rem var(--gutter); }
  .thread-composer { display: flex; flex: 0 0 auto; justify-content: center; padding: 0.5rem var(--gutter) 0.75rem; }
  .thread-separator { position: absolute; top: 0; bottom: 0; left: 0; z-index: 1; width: 1px; background: var(--border); }

  /* The phone thread sheet and its grabber, as the bottom sheet draws them. Its own compositor layer keeps Android WebView
     from painting the backdrop twice behind it, which would leave a darker band above the sheet. */
  .thread-sheet { position: absolute; inset-inline: 0; bottom: 0; display: flex; flex-direction: column; overflow: clip; background: var(--cal-bg); box-shadow: var(--floating-shadow); will-change: opacity; }
  .sheet-handle { display: flex; flex: 0 0 auto; flex-direction: column; align-items: center; gap: 0.6rem; padding-block: 0.75rem 0.5625rem; }
  .sheet-grabber { width: 2.25rem; height: 2px; border-radius: 9999px; background: var(--foreground); }
  .sheet-title { color: var(--foreground); font-size: calc(0.875rem * var(--type-scale)); font-weight: 500; line-height: 1; }

  /* Opus's turn in the thread, as the embedded execution timeline draws it. */
  .turn-row { display: grid; min-width: 0; grid-template-columns: 34px minmax(0, 1fr); align-items: start; gap: 0.65rem; padding-top: 0.45rem; }
  .turn-content { position: relative; min-width: 0; transform: translateY(-4px); }
  .turn-content > .message-actions { top: 1.25rem; }
  .turn-header { display: flex; min-height: 1.3rem; min-width: 0; align-items: baseline; gap: 0.4rem; }
  .turn-header strong { min-width: 0; overflow: hidden; color: var(--foreground); font-size: 0.875rem; font-weight: 700; text-overflow: ellipsis; white-space: nowrap; }
  .turn-header span { flex: 0 0 auto; color: var(--muted-foreground); font-size: 0.6875rem; font-weight: 400; }
  .turn-copy { min-width: 0; color: var(--foreground); font-size: 0.875rem; line-height: 1.3125rem; overflow-wrap: anywhere; }

  /* The line that tells the turn's work, with the chevron that unfolds its steps at the end of its text. */
  .process-line { display: flex; min-width: 0; min-height: 1.1875rem; align-items: center; gap: 0.4rem; margin-top: 0.125rem; color: var(--muted-foreground); font-size: 0.8125rem; line-height: 1.1875rem; }
  .process-line :global(svg) { flex: 0 0 auto; }
  .process-label { display: inline-flex; width: fit-content; min-width: 0; max-width: 100%; align-items: center; gap: 0.25rem; }
  .process-text { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .process-line.active { color: color-mix(in srgb, var(--muted-foreground) 78%, var(--foreground)); }
  .process-line.hovered { color: var(--foreground); }
  .process-line.active .process-text {
    background: linear-gradient(100deg, var(--muted-foreground) 0%, var(--muted-foreground) 42%, var(--foreground) 50%, var(--muted-foreground) 58%, var(--muted-foreground) 100%);
    background-repeat: no-repeat;
    background-size: 320% 100%;
    background-clip: text;
    color: transparent;
    -webkit-background-clip: text;
    -webkit-text-fill-color: transparent;
  }

  /* The button that stops the agent's work, under its turn and in line with the turn's text. */
  .turn-stop { margin: 0.25rem 0.75rem 0.25rem calc(34px + 0.65rem); }
  .stop-work { display: inline-flex; min-height: 1.75rem; align-items: center; gap: 0.35rem; border-radius: var(--floating-item-radius); background: var(--accent); padding: 0.25rem 0.55rem; color: var(--foreground); font-size: var(--panel-detail-font-size); }
  .stop-work.hovered { background: color-mix(in srgb, var(--destructive) 14%, var(--accent)); color: var(--destructive); }
  .stop-work.touch { min-height: 2.75rem; padding-inline: 0.85rem; }
</style>
