<script lang="ts">
  import Feather from "@lucide/svelte/icons/feather";
  import { COMPACT_IDENTITY_ICON_SIZE, COMPACT_IDENTITY_ICON_STROKE_WIDTH } from "$lib/icon-sizing";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { workspaceTabKindLabel } from "$lib/workspace-tabs/presentation";

  /**
   * A phone welcome scene's top bar in the Projects section, drawn as the phone shell draws it: the Novel project's
   * context switcher while a place in it is open, the address of the open tab, which is the Calendar or that place, and
   * the open tab count. The switcher carries `switcherCursor` and the count `tabsCursor` for the scene's touch.
   */
  let {
    height,
    identity,
    identityOpacity = 1,
    address,
    tabCount = 1,
    tabsCursor,
    switcherCursor,
    switcherOpen = false,
  }: {
    /** The bar's height in pixels. */
    height: number;
    /** What the tab shows: the Calendar, or a place in the Novel project. */
    identity: "calendar" | "project";
    /** The address the pill shows in place of the identity's name, such as a channel's `#name`. */
    address?: string;
    /** How far the address shows, from 0 to 1, as one tab gives way to another. */
    identityOpacity?: number;
    /** How many tabs the count shows. */
    tabCount?: number;
    /** The touch name of the tab count, when the scene taps it. */
    tabsCursor?: string;
    /** The touch name of the context switcher, when the scene taps it. */
    switcherCursor?: string;
    /** Whether the context switcher's navigator shows. */
    switcherOpen?: boolean;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;

  const BUTTON_CLASS = "grid size-9 shrink-0 place-items-center rounded-full bg-accent/55";
</script>

<div
  class={cn("flex shrink-0 items-center gap-0.5 bg-(--cal-bg) pr-1 text-foreground", identity === "project" ? "pl-1" : "pl-2")}
  style:height={`${height}px`}
>
  {#if identity === "project"}
    <span
      data-cursor={switcherCursor}
      class={cn("grid size-9 shrink-0 place-items-center rounded-full bg-accent/55 text-foreground", switcherOpen && "bg-accent")}
      style:opacity={identityOpacity < 1 ? identityOpacity : undefined}
    >
      <Feather size={COMPACT_IDENTITY_ICON_SIZE} strokeWidth={COMPACT_IDENTITY_ICON_STROKE_WIDTH} />
    </span>
  {/if}
  <span
    class="flex h-9 min-w-0 flex-1 items-center rounded-full bg-accent/55 px-3 text-sm"
    style:opacity={identityOpacity < 1 ? identityOpacity : undefined}
  >
    <span class="min-w-0 truncate">{address ?? (identity === "calendar" ? workspaceTabKindLabel("calendar", t) : t("vaultSetup.projects.project"))}</span>
  </span>
  <span class={BUTTON_CLASS}>
    <span
      data-cursor={tabsCursor}
      class="grid size-5.5 place-items-center rounded-md border-2 border-current text-[0.6875rem] leading-none font-semibold text-foreground tabular-nums"
    >
      {formatNumber(localization.locale, tabCount)}
    </span>
  </span>
</div>
