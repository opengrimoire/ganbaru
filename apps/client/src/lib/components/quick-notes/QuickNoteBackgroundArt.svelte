<script lang="ts">
  import type { QuickNoteBackground } from "$lib/quick-notes/types";

  /**
   * Draws a background design behind note content in the current text color, faint enough that
   * text over it keeps its contrast. The host must be `relative isolate`, so the art paints above
   * the note color and below the content.
   */
  let {
    design,
    preview = false,
  }: {
    design: QuickNoteBackground;
    /** Draws repeating designs smaller, for picker tiles. */
    preview?: boolean;
  } = $props();

  const uid = $props.id();
  const patternId = `quick-note-background-${uid}`;

  /** Tile size in pixels of each repeating design. */
  const TILE: Record<Exclude<QuickNoteBackground, "waves" | "hills">, { width: number; height: number }> = {
    dots: { width: 18, height: 18 },
    grid: { width: 22, height: 22 },
    leaves: { width: 72, height: 72 },
    stars: { width: 76, height: 76 },
    confetti: { width: 68, height: 68 },
    shapes: { width: 84, height: 84 },
    clouds: { width: 132, height: 76 },
  };

  /** Tile of a repeating design, or null for a band drawn along the bottom edge. */
  const tile = $derived(design === "waves" || design === "hills" ? null : TILE[design]);
  const leaf = "M0 0C5 -9 17 -9 22 0C17 9 5 9 0 0Z";
  const sparkle = "M0 -7Q1 -1 7 0Q1 1 0 7Q-1 1 -7 0Q-1 -1 0 -7Z";
  const cloud = "M10 30a10 10 0 0 1 4-19a14 14 0 0 1 26-3a11 11 0 0 1 14 11a8 8 0 0 1-2 11Z";
</script>

<div class="pointer-events-none absolute inset-0 -z-10 overflow-hidden" aria-hidden="true">
  {#if !tile}
    <svg
      class="absolute inset-x-0 bottom-0 h-[min(38%,9rem)] w-full"
      viewBox="0 0 400 100"
      preserveAspectRatio="none"
      fill="currentColor"
    >
      {#if design === "waves"}
        <path opacity="0.06" d="M0 34C50 18 100 18 150 32S250 50 300 34S370 14 400 24V100H0Z" />
        <path opacity="0.07" d="M0 58C60 42 110 44 170 58S280 76 340 60S390 46 400 50V100H0Z" />
        <path opacity="0.08" d="M0 80C50 70 100 70 150 80S260 92 320 82S380 72 400 76V100H0Z" />
      {:else}
        <path opacity="0.06" d="M0 52C40 30 90 20 140 40S210 70 260 46S350 6 400 30V100H0Z" />
        <path opacity="0.07" d="M0 72C70 46 120 50 180 66S300 54 340 62S385 72 400 66V100H0Z" />
        <path opacity="0.08" d="M0 88C60 76 110 78 160 86S280 92 330 84S380 80 400 84V100H0Z" />
      {/if}
    </svg>
  {:else}
    <svg class="absolute inset-0 size-full">
      <defs>
        <pattern
          id={patternId}
          width={tile.width}
          height={tile.height}
          patternUnits="userSpaceOnUse"
          patternTransform={preview ? "scale(0.6)" : undefined}
        >
          {#if design === "dots"}
            <circle cx="9" cy="9" r="1.5" fill="currentColor" opacity="0.22" />
          {:else if design === "grid"}
            <path d="M22 0H0V22" fill="none" stroke="currentColor" stroke-width="1" opacity="0.13" />
          {:else if design === "leaves"}
            <g fill="currentColor" opacity="0.1">
              <path d={leaf} transform="translate(8 22) rotate(-30)" />
              <path d={leaf} transform="translate(40 58) rotate(20)" />
            </g>
            <g fill="none" stroke="currentColor" stroke-width="1" opacity="0.12">
              <path d="M0 0H22" transform="translate(8 22) rotate(-30)" />
              <path d="M0 0H22" transform="translate(40 58) rotate(20)" />
            </g>
          {:else if design === "stars"}
            <g fill="currentColor" opacity="0.2">
              <path d={sparkle} transform="translate(20 22)" />
              <path d={sparkle} transform="translate(56 54) scale(0.7)" />
              <circle cx="54" cy="16" r="1.4" />
              <circle cx="16" cy="60" r="1.1" />
              <circle cx="38" cy="40" r="0.9" />
            </g>
          {:else if design === "confetti"}
            <g fill="currentColor" opacity="0.17">
              <rect x="-4" y="-1.5" width="8" height="3" rx="1.5" transform="translate(14 14) rotate(35)" />
              <rect x="-4" y="-1.5" width="8" height="3" rx="1.5" transform="translate(50 26) rotate(-50)" />
              <rect x="-4" y="-1.5" width="8" height="3" rx="1.5" transform="translate(26 52) rotate(-15)" />
              <circle cx="40" cy="8" r="1.8" />
              <circle cx="58" cy="56" r="1.8" />
              <circle cx="8" cy="38" r="1.4" />
            </g>
          {:else if design === "shapes"}
            <g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" opacity="0.15">
              <circle cx="18" cy="20" r="7" />
              <path d="M58 14L66 28H50Z" />
              <rect x="-6" y="-6" width="12" height="12" rx="1.5" transform="translate(26 62) rotate(18)" />
              <path d="M62 56L70 64M70 56L62 64" stroke-linecap="round" />
            </g>
          {:else if design === "clouds"}
            <g fill="currentColor" opacity="0.08">
              <path d={cloud} transform="translate(6 6)" />
              <path d={cloud} transform="translate(72 36) scale(0.75)" />
            </g>
          {/if}
        </pattern>
      </defs>
      <rect width="100%" height="100%" fill={`url(#${patternId})`} />
    </svg>
  {/if}
</div>
