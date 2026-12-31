<!--
  @component
  The voice as water behind the content of its positioned parent. The waves flow, and rise with the loudness.
-->
<script lang="ts">
  let { level }: {
    /** Eased loudness, between 0 and 1. */
    level: number;
  } = $props();

  /** Below this the waves are too low to see, so they stand still. */
  const VISIBLE_LEVEL = 0.02;
</script>

<span class="pointer-events-none absolute inset-0 overflow-hidden rounded-[inherit]" aria-hidden="true">
  <span
    class="absolute inset-0 origin-bottom transition-transform duration-150 ease-out"
    class:still={level < VISIBLE_LEVEL}
    style:transform={`scaleY(${level})`}
  >
    <!-- Each drawing is two parents wide and repeats after one, so its flow has no seam. -->
    <svg class="wave far" viewBox="0 0 4 2" preserveAspectRatio="none"><path d="M0 1C.36 .1 .64 .1 1 1S1.64 1.9 2 1 2.64 .1 3 1 3.64 1.9 4 1V2H0Z" /></svg>
    <svg class="wave near" viewBox="0 0 8 2" preserveAspectRatio="none"><path d="M0 1.2C.36 .5 .64 .5 1 1.2S1.64 1.9 2 1.2 2.64 .5 3 1.2 3.64 1.9 4 1.2 4.64 .5 5 1.2 5.64 1.9 6 1.2 6.64 .5 7 1.2 7.64 1.9 8 1.2V2H0Z" /></svg>
  </span>
</span>

<style>
  .wave {
    position: absolute;
    inset: 0 auto auto 0;
    width: 200%;
    height: 100%;
    fill: currentColor;
    animation: voice-wave-flow linear infinite;
  }

  .far { opacity: 0.16; animation-duration: 2.6s; }
  .near { opacity: 0.2; animation-duration: 1.7s; animation-direction: reverse; }
  .still .wave { animation-play-state: paused; }

  @keyframes voice-wave-flow { to { transform: translateX(-50%); } }

  @media (prefers-reduced-motion: reduce) { .wave { animation: none; } }
</style>
