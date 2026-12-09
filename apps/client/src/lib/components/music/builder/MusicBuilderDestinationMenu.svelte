<script lang="ts">
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import ListMusic from "@lucide/svelte/icons/list-music";
  import RadioTower from "@lucide/svelte/icons/radio-tower";
  import Select from "$lib/components/ui/Select.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { projectMusicBuilderDockItems } from "$lib/music/builder/navigation";
  import type { MusicBuilderDestination, MusicBuilderPrimaryDestinationKind } from "$lib/music/builder/routing";

  let {
    destination,
    reviewCount,
    showShortcuts = true,
    includeSoundscapes = true,
    onNavigate,
  }: {
    destination: MusicBuilderDestination;
    reviewCount: number;
    /** Shows each destination's number key; off where there is no keyboard. */
    showShortcuts?: boolean;
    includeSoundscapes?: boolean;
    onNavigate: (destination: MusicBuilderDestination) => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const items = $derived(projectMusicBuilderDockItems(destination, reviewCount, includeSoundscapes));
  const activeKind = $derived(items.find((item) => item.active)?.kind ?? "review");
  const options = $derived(items.map((item) => ({
    value: item.kind,
    label: label(item.kind),
    badge: item.badge === null ? undefined : formatNumber(localization.locale, item.badge),
    summary: showShortcuts && item.shortcut ? t("common.pressKey", item.shortcut) : undefined,
  })));
  const optionKeys = $derived(Object.fromEntries(items.filter((item) => item.shortcut).map((item) => [item.shortcut, item.kind])));

  function label(kind: MusicBuilderPrimaryDestinationKind): string {
    if (kind === "review") return t("music.builder.review");
    if (kind === "playlists") return t("music.builder.playlists");
    if (kind === "sources") return t("music.builder.sources");
    return t("music.builder.soundscapes");
  }

  function isDestinationKind(value: string): value is MusicBuilderPrimaryDestinationKind {
    return items.some((item) => item.kind === value);
  }

  function navigate(value: string): void {
    if (isDestinationKind(value)) onNavigate({ kind: value });
  }
</script>

{#snippet destinationIcon(kind: string)}
  {#if kind === "review"}<ListChecks size={15} class="shrink-0" />
  {:else if kind === "playlists"}<ListMusic size={15} class="shrink-0" />
  {:else if kind === "sources"}<RadioTower size={15} class="shrink-0" />
  {:else}<AudioLines size={15} class="shrink-0" />{/if}
{/snippet}

<nav class="builder-destination-menu flex h-11 min-w-0 items-center px-1.5" aria-label={t("music.builder.compactNavigation")}>
  <Select
    inline
    appearance="quiet"
    contentAlign="start"
    class="w-full max-[480px]:flex-none"
    value={activeKind}
    {options}
    onChange={navigate}
    ariaLabel={t("music.builder.compactNavigation")}
    leading={destinationIcon}
    showSelectedSummary={false}
    alignOptionSummaryEnd
    {optionKeys}
  />
</nav>

<style>
  .builder-destination-menu { border-top: 1px solid color-mix(in srgb, var(--border) 46%, transparent); }
</style>
