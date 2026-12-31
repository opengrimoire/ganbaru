<script lang="ts">
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Menu from "@lucide/svelte/icons/menu";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Plus from "@lucide/svelte/icons/plus";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import X from "@lucide/svelte/icons/x";
  import appIconUrl from "../../../../../src-tauri/icons/64x64.png";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM } from "$lib/platform";
  import { getTheme } from "$lib/stores/theme.svelte";
  import {
    BLOCKER_APP_HOSTS,
    BLOCKER_APP_NAMES,
    BLOCKER_CURSOR_TARGETS,
    type BlockerApp,
    type BlockerBrowserFrame,
    type BlockerBrowserPage,
  } from "$lib/vault/welcome-blocker";
  import { LIMITS_BUDGET_MINUTES } from "$lib/vault/welcome-limits-scene";
  import { WELCOME_CURSOR_BROWSER_SIZE_PX, type WelcomeCursorScript } from "$lib/vault/welcome-cursor";
  import WelcomeCursor from "./WelcomeCursor.svelte";
  import WelcomeParodyFeed from "./WelcomeParodyFeed.svelte";
  import WelcomeParodyIcon, { MAIL_COLORS } from "./WelcomeParodyIcon.svelte";

  /**
   * A laptop's browser in the distraction blocker's welcome scenes, with its tabs, and the Ganbaru extension and the
   * browser's menu beside the address bar. A tab shows a parody mail inbox, a new tab, a parody app's website, or the
   * extension's real block page, with the text and the light or dark colors of `extensions/chromium`. It fills the room it
   * is given, and a mouse pointer moves over it by `cursor`, clipped to its screen.
   */
  let {
    frame,
    width,
    cursor,
    elapsed,
  }: {
    frame: BlockerBrowserFrame;
    /** The browser's width in logical pixels, bezel included. */
    width: number;
    cursor: WelcomeCursorScript;
    elapsed: number;
  } = $props();

  const { t } = getLocalization();
  const theme = getTheme();

  /** The bezel around the screen, in pixels (`p-1.5`). */
  const BEZEL = 6;

  /** The block page's background in each scheme; its other colors are those of the default theme that paints the browser. */
  const BLOCK_PAGE_BG = { light: "#ffffff", dark: "#151518" } as const;
  /** How far each site's feed scrolls at its end, in pixels; Bluedit's tall media needs more to read as a scroll. */
  const FEED_TRAVEL: Readonly<Record<BlockerApp, number>> = { y: 150, bluedit: 280, egogram: 150 };
  /** The inbox's folder labels, as fractions of the side bar's width; the first is the inbox itself, selected. */
  const MAIL_FOLDERS = [0.7, 0.55, 0.8, 0.45, 0.6];
  /** The inbox's messages: each sender's width in pixels, its subject's as a fraction of the room left, and if unread. */
  const MAIL_ROWS: readonly { sender: number; subject: number; unread: boolean }[] = [
    { sender: 42, subject: 0.86, unread: true },
    { sender: 30, subject: 0.64, unread: true },
    { sender: 50, subject: 0.92, unread: false },
    { sender: 36, subject: 0.58, unread: false },
    { sender: 46, subject: 0.78, unread: false },
    { sender: 28, subject: 0.7, unread: false },
    { sender: 40, subject: 0.5, unread: false },
    { sender: 34, subject: 0.84, unread: false },
    { sender: 48, subject: 0.66, unread: false },
    { sender: 32, subject: 0.74, unread: false },
  ];
  /** The compose button's and the selected folder's tint, from the mail site's blue. */
  const COMPOSE_BG = `color-mix(in srgb, ${MAIL_COLORS.blue} 18%, transparent)`;
  /** Apple's windows keep their controls on the left; other systems keep them on the right. */
  const CONTROLS_LEADING = BUILD_PLATFORM === "macos" || BUILD_PLATFORM === "ios";

  const page = $derived(frame.page);
  const blockView = $derived(page.kind === "block" ? blockPageView(page) : null);

  /** Minutes as the block page writes them, in hours and minutes. */
  function pageTime(minutes: number): string {
    return t("vaultSetup.ownLimits.time", Math.floor(minutes / 60), minutes % 60);
  }

  /** The block page's texts, whose title also names its tab: why the site is blocked, and until when. */
  function blockPageView(block: Extract<BlockerBrowserPage, { kind: "block" }>): { title: string; copy: string; detail: string | null } {
    const host = BLOCKER_APP_HOSTS[block.app];
    const category = t("settings.distractions.browser.categoryLabel.socialMedia");
    if (block.reason === "limit") {
      return {
        title: t("vaultSetup.blocker.limitReached", host, category),
        copy: t("vaultSetup.blocker.limitReturn", pageTime(LIMITS_BUDGET_MINUTES)),
        detail: null,
      };
    }
    const time = pageTime(block.minutesLeft);
    return {
      title: t("vaultSetup.blocker.blockedAs", host, category),
      copy: t("vaultSetup.blocker.encouragement"),
      detail: block.phase === "break" ? t("vaultSetup.blocker.breakLeft", time) : t("vaultSetup.blocker.focusLeft", time),
    };
  }
</script>

{#snippet controls()}
  <span class="flex h-6 shrink-0 items-center gap-1 px-1" aria-hidden="true">
    <span class="size-2 rounded-full bg-foreground/15"></span>
    <span class="size-2 rounded-full bg-foreground/15"></span>
    <span class="size-2 rounded-full bg-foreground/15"></span>
  </span>
{/snippet}

<div class="h-full rounded-3xl bg-foreground/6 p-1.5">
  <div class="relative flex h-full flex-col overflow-hidden rounded-2xl bg-background text-foreground">
    <div class="flex h-7 shrink-0 items-end gap-1 bg-foreground/5 px-1.5">
      {#if CONTROLS_LEADING}{@render controls()}{/if}
      {#each frame.tabs as tab, index (index)}
        <span
          class="flex h-6 max-w-32 min-w-0 flex-1 items-center gap-1.5 rounded-t-md px-2 text-[10px]"
          class:bg-background={tab.active}
          class:text-muted-foreground={!tab.active}
        >
          {#if tab.content === "mail"}
            <WelcomeParodyIcon app="mail" size={11} />
            <span class="min-w-0 flex-1 truncate">{t("vaultSetup.blocker.mailTab")}</span>
          {:else if tab.content === "blank"}
            <span class="min-w-0 flex-1 truncate">{t("vaultSetup.blocker.newTab")}</span>
          {:else if tab.content === "blocked"}
            <img src={appIconUrl} alt="" class="size-3 shrink-0 rounded-[22%]" draggable="false" />
            <span class="min-w-0 flex-1 truncate">{blockView?.title}</span>
          {:else}
            <WelcomeParodyIcon app={tab.content} size={11} />
            <span class="min-w-0 flex-1 truncate">
              {tab.content === "y" ? t("vaultSetup.blocker.yTab", BLOCKER_APP_NAMES.y) : BLOCKER_APP_NAMES[tab.content]}
            </span>
          {/if}
          <span class="flex shrink-0" data-cursor={tab.active ? BLOCKER_CURSOR_TARGETS.tabClose : undefined}>
            <X size={10} strokeWidth={1.8} class="opacity-60" aria-hidden="true" />
          </span>
        </span>
      {/each}
      <span class="mb-0.5 grid size-5 shrink-0 place-items-center rounded-md text-muted-foreground" data-cursor={BLOCKER_CURSOR_TARGETS.newTab}>
        <Plus size={12} strokeWidth={1.8} aria-hidden="true" />
      </span>
      <span class="flex-1"></span>
      {#if !CONTROLS_LEADING}{@render controls()}{/if}
    </div>

    <div class="relative flex h-8 shrink-0 items-center gap-2 border-b border-border px-2.5 text-muted-foreground">
      <ArrowLeft size={12} strokeWidth={1.8} class="shrink-0" aria-hidden="true" />
      <ArrowRight size={12} strokeWidth={1.8} class="shrink-0 opacity-50" aria-hidden="true" />
      <RotateCw size={11} strokeWidth={1.8} class="shrink-0" aria-hidden="true" />
      <span
        class="flex h-5 min-w-0 flex-1 items-center gap-1.5 rounded-full bg-foreground/6 px-2.5 text-[10px] text-foreground"
        data-cursor={BLOCKER_CURSOR_TARGETS.address}
      >
        {#if frame.address.kind === "extension"}
          <span class="-ml-2 flex shrink-0 items-center gap-1 rounded-full bg-background px-1.5 py-px">
            <img src={appIconUrl} alt="" class="size-2.5 rounded-[22%]" draggable="false" />
            {t("common.appName")}
          </span>
          <span class="h-1.5 w-1/4 rounded-full bg-foreground/12"></span>
        {:else if frame.address.kind === "typed"}
          <span class="flex min-w-0 items-center">
            <span class="truncate whitespace-pre">{frame.address.text}</span>
            <span class="h-3 w-px shrink-0 bg-foreground" style:opacity={frame.address.caret ? 1 : 0}></span>
          </span>
        {:else}
          <span class="truncate">{frame.address.host}</span>
        {/if}
      </span>
      <img src={appIconUrl} alt="" class="size-3.5 shrink-0 rounded-[22%]" draggable="false" />
      <Menu size={12} strokeWidth={1.8} class="shrink-0" aria-hidden="true" />
      {#if frame.loading > 0}
        <span class="absolute bottom-0 left-0 h-0.5 bg-primary" style:width={`${frame.loading * 100}%`}></span>
      {/if}
    </div>

    <div class="relative min-h-0 flex-1 overflow-hidden" data-cursor={BLOCKER_CURSOR_TARGETS.page}>
      <div class="absolute inset-0" style:opacity={frame.pageIn}>
        {#if page.kind === "feed"}
          <WelcomeParodyFeed app={page.app} scroll={page.scroll} travel={FEED_TRAVEL[page.app]} />
        {:else if page.kind === "mail"}
          <!-- The inbox: a compose button and folders on the side, and a list of messages, the unread ones darker. -->
          <div class="absolute inset-0 flex overflow-hidden bg-foreground/4">
            <div class="flex w-20 shrink-0 flex-col gap-1 px-1.5 pt-2">
              <span class="mb-1 flex h-6 items-center gap-1.5 rounded-lg px-2" style:background-color={COMPOSE_BG}>
                <Pencil size={10} strokeWidth={2} class="shrink-0" aria-hidden="true" />
                <span class="h-1.5 w-7 rounded-full bg-foreground/30"></span>
              </span>
              {#each MAIL_FOLDERS as fraction, index (index)}
                <span class="flex h-3.5 shrink-0 items-center rounded-full px-2" style:background-color={index === 0 ? COMPOSE_BG : undefined}>
                  <span class="h-1.5 rounded-full bg-foreground/15" style:width={`${fraction * 100}%`}></span>
                </span>
              {/each}
            </div>
            <div class="mt-1.5 mr-1.5 flex min-w-0 flex-1 flex-col overflow-hidden rounded-t-lg bg-background">
              {#each MAIL_ROWS as row, index (index)}
                <span class="flex h-6 shrink-0 items-center gap-2 border-b border-border px-2.5">
                  <span
                    class="h-1.5 shrink-0 rounded-full {row.unread ? 'bg-foreground/45' : 'bg-foreground/15'}"
                    style:width={`${row.sender}px`}
                  ></span>
                  <span
                    class="h-1.5 min-w-0 rounded-full {row.unread ? 'bg-foreground/25' : 'bg-foreground/10'}"
                    style:width={`${row.subject * 100}%`}
                  ></span>
                </span>
              {/each}
            </div>
          </div>
        {:else if page.kind === "blank"}
          <div class="absolute inset-0 bg-background"></div>
        {:else if blockView}
          <div
            class="absolute inset-0 flex flex-col items-center justify-center px-4 text-center text-[10.5px] leading-4"
            style:background-color={BLOCK_PAGE_BG[theme.current.iconLabel]}
          >
            <WelcomeParodyIcon app={page.app} size={24} />
            <p class="mt-3 max-w-full text-[18px] leading-6 font-semibold tracking-[-0.02em] text-balance">{blockView.title}</p>
            <p class="mt-1.5 text-balance text-muted-foreground">{blockView.copy}</p>
            {#if blockView.detail !== null}<p class="mt-2.5 font-medium tabular-nums">{blockView.detail}</p>{/if}
            <span class="mt-4 flex h-6 items-center rounded-md bg-primary px-3 text-[10px] font-medium text-primary-foreground">
              {t("titleBar.tab.closeTab")}
            </span>
          </div>
        {/if}
      </div>
    </div>
    <WelcomeCursor script={cursor} {elapsed} width={width - 2 * BEZEL} size={WELCOME_CURSOR_BROWSER_SIZE_PX} />
  </div>
</div>
