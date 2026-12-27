<script lang="ts">
  import { cn } from "$lib/utils";

  /** A thin bar for work that a person waits for, moving on its own while how much is left is unknown. */
  let { value, label, class: className }: {
    /** The share that is done, from 0 to 1, or `null` while it is unknown. */
    value: number | null;
    /** What is in progress, for screen readers. */
    label: string;
    class?: string;
  } = $props();

  const percent = $derived(value === null ? null : Math.round(Math.min(1, Math.max(0, value)) * 100));
</script>

<div
  class={cn("progress-track", className)}
  role="progressbar"
  aria-label={label}
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={percent ?? undefined}
>
  <span class={["progress-fill", percent === null && "progress-unknown"]} style:width={percent === null ? undefined : `${percent}%`}></span>
</div>

<style>
  .progress-track { height: 0.25rem; width: 100%; overflow: hidden; border-radius: 999px; background: color-mix(in srgb, var(--foreground) 12%, transparent); }
  .progress-fill { display: block; height: 100%; border-radius: inherit; background: var(--primary); transition: width 300ms ease; }
  .progress-unknown { width: 35%; animation: progress-slide 1400ms ease-in-out infinite; }
  @keyframes progress-slide {
    from { transform: translateX(-100%); }
    to { transform: translateX(286%); }
  }
  @media (prefers-reduced-motion: reduce) {
    .progress-fill { transition: none; }
    .progress-unknown { width: 100%; animation: none; opacity: 0.4; }
  }
</style>
