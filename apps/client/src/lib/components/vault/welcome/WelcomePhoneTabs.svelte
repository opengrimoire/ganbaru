<script lang="ts">
  import type { Snippet } from "svelte";
  import Calendar from "@lucide/svelte/icons/calendar";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import LayoutGrid from "@lucide/svelte/icons/layout-grid";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import WelcomeCalendarDay from "$lib/components/vault/welcome/WelcomeCalendarDay.svelte";
  import WelcomePhoneNotePage from "$lib/components/vault/welcome/WelcomePhoneNotePage.svelte";
  import WelcomePhoneTabPage from "$lib/components/vault/welcome/WelcomePhoneTabPage.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { CHAT_TAB_CARD_TARGET, chatCardLifted, chatCardMoved, chatCardOver, chatCardScale, chatSheetClosed } from "$lib/vault/welcome-chat-tabs";
  import { WELCOME_PLACE_COLORS } from "$lib/vault/welcome-places";

  /**
   * The phone's tabs in the welcome scene on Chat, drawn as the tab switcher draws them in its drawer: the Calendar, the
   * channel that is showing, and a note, each with its page in its card, and the note's card is held and dropped onto the
   * channel's to make a tab group.
   */
  let {
    elapsed,
    headerHeight,
    channel,
    note,
    channelPage,
    pageWidth,
    pageHeight,
    group,
  }: {
    elapsed: number;
    /** The header's height in pixels, which matches the scene's top bar. */
    headerHeight: number;
    /** The channel's address and the note's name, which title their cards. */
    channel: string;
    note: string;
    /** Draws the channel's page as the phone shows it. */
    channelPage: Snippet;
    /** The size of a tab's page in logical pixels, without the phone's bars. */
    pageWidth: number;
    pageHeight: number;
    /** The tab group once the cards make one, with its title and its color. */
    group: { title: string; color: string } | null;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;

  /** The open tabs, and the pages a group's card has room for. */
  const TAB_COUNT = 3;
  const GROUP_TABS = 2;
  const GROUP_CELLS = 4;
  /** The gap between cards, as the grid's `gap-3` sets it. */
  const CARD_GAP = "0.75rem";

  /** The pages are drawn once the thread's sheet is away, in the rest before the swipe, so nothing mounts during it. */
  const pagesDrawn = $derived(chatSheetClosed(elapsed) >= 1);
  const moved = $derived(chatCardMoved(elapsed));
  const lifted = $derived(chatCardLifted(elapsed));
  const scale = $derived(chatCardScale(elapsed));
</script>

{#snippet tabIcon(project: boolean, size: number, strokeWidth: number)}
  {#if project}
    <ProjectAvatar place={{ name: t("vaultSetup.projects.project"), color: WELCOME_PLACE_COLORS.novel }} {size} class="shrink-0" />
  {:else}
    <Calendar {size} {strokeWidth} class="shrink-0" />
  {/if}
{/snippet}

{#snippet groupedTabIcon()}{@render tabIcon(true, 12, 1.8)}{/snippet}
{#snippet calendarPage()}<WelcomeCalendarDay />{/snippet}
{#snippet notePage()}<WelcomePhoneNotePage />{/snippet}

{#snippet tabCard(title: string, project: boolean, active: boolean, page: Snippet)}
  <div class={cn("flex aspect-3/4 flex-col overflow-hidden rounded-2xl p-1 pt-0", active ? "bg-primary text-primary-foreground" : "bg-accent")}>
    <div class="flex h-9 shrink-0 items-center gap-2 pl-2">
      {@render tabIcon(project, 15, 1.8)}
      <span class="min-w-0 flex-1 truncate text-xs font-medium">{title}</span>
      <span class="-mr-1 grid size-9 shrink-0 place-items-center"><X size={16} strokeWidth={2} /></span>
    </div>
    <WelcomePhoneTabPage page={pagesDrawn ? page : null} {pageWidth} {pageHeight} class="flex-1 rounded-xl" />
  </div>
{/snippet}

<div class="flex min-h-0 flex-1 flex-col text-foreground">
  <div class="flex shrink-0 items-center gap-1 pr-1 pl-3" style:height={`${headerHeight}px`}>
    <span class="grid size-9 shrink-0 place-items-center rounded-xl bg-primary text-primary-foreground"><Plus size={20} strokeWidth={2} /></span>
    <div class="flex min-w-0 flex-1 justify-center">
      <div class="flex h-10 items-center rounded-xl bg-accent/55 p-1">
        <span class="flex h-8 w-11 items-center justify-center rounded-lg bg-accent">
          <span class="grid size-5 place-items-center rounded-sm border-2 border-current text-[0.625rem] leading-none font-semibold tabular-nums">
            {formatNumber(localization.locale, TAB_COUNT)}
          </span>
        </span>
        <span class="flex h-8 w-11 items-center justify-center rounded-lg text-muted-foreground"><LayoutGrid size={19} strokeWidth={1.8} /></span>
      </div>
    </div>
    <span class="grid size-10 shrink-0 place-items-center text-muted-foreground"><EllipsisVertical size={20} strokeWidth={1.8} /></span>
  </div>

  <div class="shrink-0 px-3 py-1.5">
    <span class="flex h-10 items-center gap-2 rounded-full bg-accent/70 px-3.5 text-muted-foreground">
      <Search size={16} strokeWidth={1.5} class="shrink-0" />
      <span class="min-w-0 truncate">{t("mobile.tabs.searchTabs")}</span>
    </span>
  </div>

  <div class="min-h-0 flex-1 overflow-hidden px-3 pt-1.5 pb-3">
    <div class="grid grid-cols-2 gap-3">
      {@render tabCard(t("titleBar.tab.calendar"), false, false, calendarPage)}
      {#if group}
        <div class="relative flex aspect-3/4 flex-col overflow-hidden rounded-2xl bg-accent p-1 pt-0">
          <div class="flex h-9 shrink-0 items-center gap-2 pr-9 pl-2">
            <span class="size-3.5 shrink-0 rounded-full" style:background-color={group.color}></span>
            <span class="min-w-0 flex-1 truncate text-xs font-medium">{group.title}</span>
          </div>
          <span class="absolute top-0 right-0 grid size-9 place-items-center"><EllipsisVertical size={16} strokeWidth={2} /></span>
          <div class="grid min-h-0 flex-1 grid-cols-2 grid-rows-2 gap-1">
            {#each [channelPage, notePage] as page, index (index)}
              <WelcomePhoneTabPage page={pagesDrawn ? page : null} {pageWidth} {pageHeight} icon={groupedTabIcon} class="rounded-lg" />
            {/each}
            {#each { length: GROUP_CELLS - GROUP_TABS } as _, index (index)}
              <div class="rounded-lg bg-(--cal-bg) opacity-40"></div>
            {/each}
          </div>
        </div>
      {:else}
        <div class="relative">
          {#if chatCardOver(elapsed)}
            <span class="pointer-events-none absolute -inset-1 z-10 rounded-[1.25rem] border-3 border-foreground/80"></span>
          {/if}
          {@render tabCard(channel, true, true, channelPage)}
        </div>
        <!-- The outer element only moves, so the finger that holds it is not shifted as the card inside changes size. -->
        <div
          data-cursor={CHAT_TAB_CARD_TARGET}
          class={cn("relative", lifted && "z-10 opacity-90")}
          style:transform={moved > 0 ? `translate(calc((100% + ${CARD_GAP}) * ${moved}), calc((100% + ${CARD_GAP}) * ${-moved}))` : undefined}
        >
          <div style:transform={scale === 1 ? undefined : `scale(${scale})`}>{@render tabCard(note, true, false, notePage)}</div>
        </div>
      {/if}
    </div>
  </div>
</div>
