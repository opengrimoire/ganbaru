<script lang="ts">
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { WELCOME_PLACE_COLORS } from "$lib/vault/welcome-places";
  import { COMPACT_IDENTITY_AVATAR_SIZE } from "$lib/icon-sizing";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  /**
   * A phone welcome scene's top bar in the Projects section, drawn as the phone shell draws it: the Novel project's
   * context switcher, the address of the place the open tab shows, and the open tab count. The switcher carries
   * `switcherCursor` for the scene's touch.
   */
  let {
    height,
    place,
    switcherCursor,
    switcherOpen = false,
  }: {
    /** The bar's height in pixels. */
    height: number;
    /** The address of the Novel project's place the tab shows, such as a channel's `#name`. */
    place: string;
    /** The touch name of the context switcher, when the scene taps it. */
    switcherCursor?: string;
    /** Whether the context switcher's navigator shows. */
    switcherOpen?: boolean;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;

  /** The tabs the count shows: the scene's own. */
  const TAB_COUNT = 1;
  const BUTTON_CLASS = "grid size-9 shrink-0 place-items-center rounded-full bg-accent/55";
</script>

<div
  class="flex shrink-0 items-center gap-0.5 bg-(--cal-bg) px-1 text-foreground"
  style:height={`${height}px`}
>
  <span data-cursor={switcherCursor} class={cn(BUTTON_CLASS, switcherOpen && "bg-accent")}>
    <ProjectAvatar place={{ name: t("vaultSetup.projects.project"), color: WELCOME_PLACE_COLORS.novel }} size={COMPACT_IDENTITY_AVATAR_SIZE} />
  </span>
  <span class="flex h-9 min-w-0 flex-1 items-center rounded-full bg-accent/55 px-3 text-sm">
    <span class="min-w-0 truncate">{place}</span>
  </span>
  <span class={BUTTON_CLASS}>
    <span
      class="grid size-5.5 place-items-center rounded-md border-2 border-current text-[0.6875rem] leading-none font-semibold text-foreground tabular-nums"
    >
      {formatNumber(localization.locale, TAB_COUNT)}
    </span>
  </span>
</div>
