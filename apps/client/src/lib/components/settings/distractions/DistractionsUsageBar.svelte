<script lang="ts" module>
  import type { DistractionsUsageSourceType } from "$lib/distractions";

  /** One place a segment was used from. */
  export interface UsageBarSource {
    sourceType: DistractionsUsageSourceType;
    sourceKey: string;
    label: string;
    usedSeconds: number;
  }

  /** One colored part of a usage bar: a service, or what is left of a category or an entry. */
  export interface UsageBarSegment {
    key: string;
    label: string;
    color: string;
    usedSeconds: number;
    widthPercent: number;
    sources: UsageBarSource[];
  }
</script>

<script lang="ts">
  import { tick } from "svelte";
  import Globe from "@lucide/svelte/icons/globe";
  import Monitor from "@lucide/svelte/icons/monitor";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import { calculateTooltipPosition } from "$lib/components/ui/tooltip";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { portal } from "$lib/utils/portal";

  /**
   * The usage bar of one budget, with a part for each service. Pointing at it, or pressing it on a touch screen, lists
   * what each part used and from where: a website, a phone app, or a desktop app.
   */
  let {
    segments,
    heading,
    formatSeconds,
    onOpen = () => {},
  }: {
    segments: readonly UsageBarSegment[];
    /** Names the period of the bar above its details. */
    heading: string;
    formatSeconds: (seconds: number) => string;
    /** Runs when the details open, for data that only they need. */
    onOpen?: () => void;
  } = $props();

  const { t } = getLocalization();

  const SOURCE_ICONS = { website: Globe, "mobile-app": Smartphone, "desktop-app": Monitor } as const;
  const SOURCE_LABEL_KEYS = {
    website: "settings.distractions.limits.sourceWebsite",
    "mobile-app": "settings.distractions.limits.sourcePhoneApp",
    "desktop-app": "settings.distractions.limits.sourceDesktopApp",
  } as const;

  /** Whether the details show, and whether the pointer that rests on the bar opened them. */
  type Details = { phase: "closed" } | { phase: "open"; hovered: boolean; style: string | null };

  let details = $state<Details>({ phase: "closed" });
  let anchorEl: HTMLButtonElement | undefined = $state();
  let detailsEl: HTMLDivElement | undefined = $state();

  async function open(hovered: boolean): Promise<void> {
    if (details.phase === "open" || segments.length === 0) return;
    details = { phase: "open", hovered, style: null };
    onOpen();
    await tick();
    if (details.phase !== "open" || !anchorEl || !detailsEl) return;
    const position = calculateTooltipPosition(
      anchorEl.getBoundingClientRect(),
      detailsEl.getBoundingClientRect(),
      { width: window.innerWidth, height: window.innerHeight },
      { gap: 6 },
    );
    details = { ...details, style: `left: ${position.left}px; top: ${position.top}px;` };
  }

  function close(): void {
    details = { phase: "closed" };
  }

  function toggle(): void {
    // A click that follows the hover that opened the details keeps them.
    if (details.phase === "open" && !details.hovered) close();
    else if (details.phase === "open") details = { ...details, hovered: false };
    else void open(false);
  }

  $effect(() => {
    if (details.phase !== "open") return;
    const closeOutside = (event: Event) => {
      if (event.target instanceof Node && anchorEl?.contains(event.target)) return;
      close();
    };
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };
    document.addEventListener("pointerdown", closeOutside, true);
    document.addEventListener("keydown", closeOnEscape, true);
    window.addEventListener("scroll", close, true);
    window.addEventListener("resize", close);
    return () => {
      document.removeEventListener("pointerdown", closeOutside, true);
      document.removeEventListener("keydown", closeOnEscape, true);
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("resize", close);
    };
  });
</script>

{#snippet sourceIcon(sourceType: DistractionsUsageSourceType)}
  {@const Icon = SOURCE_ICONS[sourceType]}
  <span class="flex shrink-0 text-muted-foreground" role="img" aria-label={t(SOURCE_LABEL_KEYS[sourceType])}>
    <Icon size={12} strokeWidth={2} />
  </span>
{/snippet}

<!-- The padding makes the thin bar easy to point at and to press. -->
<button
  type="button"
  bind:this={anchorEl}
  class="-my-2 block w-full cursor-default py-2 disabled:pointer-events-none"
  disabled={segments.length === 0}
  aria-label={t("settings.distractions.limits.usageDetails")}
  aria-expanded={details.phase === "open"}
  data-app-tooltip-disabled="true"
  onpointerenter={(event) => { if (event.pointerType === "mouse") void open(true); }}
  onpointerleave={(event) => { if (event.pointerType === "mouse") close(); }}
  onblur={close}
  onclick={toggle}
>
  <span class="flex h-1.5 overflow-hidden rounded-full bg-muted">
    {#each segments as segment (segment.key)}
      <span
        class="h-full first:rounded-l-full last:rounded-r-full"
        style={`width: ${segment.widthPercent}%; background-color: ${segment.color};`}
      ></span>
    {/each}
  </span>
</button>

{#if details.phase === "open"}
  <div
    use:portal
    bind:this={detailsEl}
    role="tooltip"
    class="surface-floating pointer-events-none fixed z-2147483000 flex w-max max-w-[min(20rem,calc(100vw-1rem))] flex-col gap-2 px-3 py-2.5 text-[0.8rem]"
    class:invisible={details.style === null}
    style={details.style ?? "left: 0; top: 0;"}
  >
    <div class="font-medium text-foreground">{heading}</div>
    {#each segments as segment (segment.key)}
      {@const only = segment.sources.length === 1 ? segment.sources[0] : undefined}
      <div class="flex min-w-0 flex-col gap-1">
        <div class="flex min-w-0 items-center gap-2">
          <span class="size-2 shrink-0 rounded-full" style={`background-color: ${segment.color};`} aria-hidden="true"></span>
          {#if only}
            {@render sourceIcon(only.sourceType)}
          {/if}
          <span class="min-w-0 flex-1 truncate text-foreground">{segment.label}</span>
          <span class="shrink-0 pl-2 text-muted-foreground tabular-nums">{formatSeconds(segment.usedSeconds)}</span>
        </div>
        {#if !only}
          {#each segment.sources as source (`${source.sourceType}:${source.sourceKey}`)}
            <div class="flex min-w-0 items-center gap-2 pl-4 text-muted-foreground">
              {@render sourceIcon(source.sourceType)}
              <span class="min-w-0 flex-1 truncate">{source.label}</span>
              <span class="shrink-0 pl-2 tabular-nums">{formatSeconds(source.usedSeconds)}</span>
            </div>
          {/each}
        {/if}
      </div>
    {/each}
  </div>
{/if}
