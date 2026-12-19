<script lang="ts">
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { WELCOME_PLACE_COLORS } from "$lib/vault/welcome-places";
  import { MOBILE_CHROME_AVATAR_SIZE } from "$lib/icon-sizing";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /**
   * A phone welcome scene's top bar in the Projects section, drawn as the phone shell draws it: the Novel project's
   * context switcher, the address of the place the open tab shows, and the open tab count.
   */
  let {
    height,
    place,
    tabCount = 1,
  }: {
    /** The bar's height in pixels. */
    height: number;
    /** The address of the Novel project's place the tab shows, such as a channel's `#name`. */
    place: string;
    /** How many tabs the count shows. */
    tabCount?: number;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;

  const BUTTON_CLASS = "flex h-12 w-(--mobile-chrome-column) shrink-0 items-center justify-center";
</script>

<div
  class="flex shrink-0 items-center gap-0.5 bg-(--cal-bg) px-(--mobile-chrome-inset) text-foreground"
  style:height={`${height}px`}
>
  <span class={BUTTON_CLASS}>
    <span class="grid place-items-center">
      <ProjectAvatar place={{ name: t("vaultSetup.projects.project"), color: WELCOME_PLACE_COLORS.novel }} size={MOBILE_CHROME_AVATAR_SIZE} class="border-0!" />
    </span>
  </span>
  <span class="flex h-10 min-w-0 flex-1 items-center rounded-full bg-accent/55 px-3.5 font-medium">
    <span class="min-w-0 truncate">{place}</span>
  </span>
  <span class={BUTTON_CLASS}>
    <span class="grid size-6 place-items-center rounded-[22%] border-[1.25px] border-current text-xs leading-none font-semibold tabular-nums">
      {formatNumber(localization.locale, tabCount)}
    </span>
  </span>
</div>
