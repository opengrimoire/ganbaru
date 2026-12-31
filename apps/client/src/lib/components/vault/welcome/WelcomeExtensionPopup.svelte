<script lang="ts" module>
  import type { MusicTabService } from "$lib/api/music";

  /** The popup's size in logical pixels, in the proportions of the real one. */
  export const EXTENSION_POPUP_W = 190;
  export const EXTENSION_POPUP_H = 246;

  /** The session that the popup counts down. */
  export interface ExtensionPopupSession {
    /** How far the session shows instead of its absence, from 0 to 1. */
    shown: number;
    /** The part of the session that is left, from 0 to 1. */
    left: number;
    /** The time that is left, as text. */
    time: string;
    /** How far the sign of a faster time shows, from 0 to 1. */
    fast: number;
  }
</script>

<script lang="ts">
  import FastForward from "@lucide/svelte/icons/fast-forward";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** The popup of the browser extension as the scenes draw it: the session's ring, then the switch of each music service. */
  let { enabled, session = null, cursorService, cursorTarget }: {
    /** How far the switch of each service is on, from 0 to 1. */
    enabled: Readonly<Record<MusicTabService, number>>;
    session?: ExtensionPopupSession | null;
    /** The service whose switch the scene's pointer clicks, and the name the pointer finds it by. */
    cursorService?: MusicTabService;
    cursorTarget?: string;
  } = $props();

  /** The switches, in the order of the real popup. */
  const SERVICES: readonly MusicTabService[] = ["youtube", "spotify"];
  const RING_SIZE = 132;
  const RING_STROKE = 5;
  /** Leaves room around the stroke, whose edge a scaled scene would otherwise cut at the box of the drawing. */
  const RING_RADIUS = 61.5;

  const { t } = getLocalization();
  const shown = $derived(session?.shown ?? 0);
</script>

<div
  class="flex flex-col overflow-hidden rounded-xl border border-border bg-background text-[11px] shadow-lg"
  style:width={`${EXTENSION_POPUP_W}px`}
  style:height={`${EXTENSION_POPUP_H}px`}
>
  <span class="grid min-h-0 flex-1 place-items-center *:col-start-1 *:row-start-1">
    <svg width={RING_SIZE} height={RING_SIZE} viewBox={`0 0 ${RING_SIZE} ${RING_SIZE}`} fill="none" stroke="currentColor" stroke-width={RING_STROKE}>
      <circle class="opacity-12" cx={RING_SIZE / 2} cy={RING_SIZE / 2} r={RING_RADIUS} />
      {#if session && session.left > 0}
        <circle
          cx={RING_SIZE / 2}
          cy={RING_SIZE / 2}
          r={RING_RADIUS}
          pathLength="100"
          stroke-dasharray={`${session.left * 100} 100`}
          stroke-linecap="round"
          transform={`rotate(-90 ${RING_SIZE / 2} ${RING_SIZE / 2})`}
          opacity={0.72 * shown}
        />
      {/if}
    </svg>
    <span class="text-muted-foreground" style:opacity={1 - shown}>{t("musicTabScene.noSession")}</span>
    {#if session}
      <span class="relative flex flex-col items-center" style:opacity={shown}>
        <FastForward size={14} fill="currentColor" strokeWidth={1.5} class="absolute -top-4" style={`opacity: ${session.fast}`} />
        <span class="text-[26px] leading-8 font-semibold tabular-nums">{session.time}</span>
        <span class="text-muted-foreground">{t("musicTabScene.focus")}</span>
      </span>
    {/if}
  </span>
  <span class="flex shrink-0 flex-col border-t border-border py-1">
    {#each SERVICES as service (service)}
      <span class="flex h-8 items-center justify-between gap-2 px-3">
        <span class="truncate">{t(`music.tabAccess.${service}.switchLabel`)}</span>
        <span
          class="relative block h-4 w-7 shrink-0 overflow-hidden rounded-full bg-foreground/12"
          data-cursor={service === cursorService ? cursorTarget : undefined}
        >
          <span class="absolute inset-0 bg-primary" style:opacity={enabled[service]}></span>
          <span
            class="absolute top-0.5 left-0.5 size-3 rounded-full"
            style:background={`color-mix(in srgb, var(--primary-foreground) ${enabled[service] * 100}%, var(--muted-foreground))`}
            style:transform={`translateX(${enabled[service] * 100}%)`}
          ></span>
        </span>
      </span>
    {/each}
  </span>
</div>
