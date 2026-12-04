<script lang="ts">
  import { onDestroy } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import CopyX from "@lucide/svelte/icons/copy-x";
  import { cn } from "$lib/utils";
  import { writeTextToClipboard } from "$lib/utils/clipboard";

  type CopyFeedback = "idle" | "done" | "failed";

  const FEEDBACK_MS = 1_600;

  /**
   * An icon button that copies `text`, with the same feedback as a notice's copy: a check after it copied, a crossed
   * copy icon after it failed, then the copy icon again. `spinning` turns the icon while the text is being replaced,
   * such as a code made again, and keeps the button from copying the text it replaces.
   */
  let {
    text,
    label,
    copiedLabel,
    failedLabel,
    spinning = false,
    disabled = false,
    class: className = "",
  }: {
    text: string;
    /** Names the button and its tooltip. */
    label: string;
    /** Announced after the text reached the clipboard. */
    copiedLabel: string;
    /** Announced, and named on the button, after the copy failed. */
    failedLabel: string;
    spinning?: boolean;
    disabled?: boolean;
    class?: string;
  } = $props();

  let feedback = $state<CopyFeedback>("idle");
  /** Names the latest press, so feedback from an earlier press never resets a later one. */
  let cycle = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;

  function show(next: CopyFeedback, pressed: number): void {
    if (pressed !== cycle) return;
    feedback = next;
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(() => {
      timer = null;
      if (pressed === cycle) feedback = "idle";
    }, FEEDBACK_MS);
  }

  async function copy(): Promise<void> {
    if (spinning || disabled) return;
    const pressed = ++cycle;
    try {
      await writeTextToClipboard(text);
      show("done", pressed);
    } catch (error: unknown) {
      console.warn("Copy failed", error);
      show("failed", pressed);
    }
  }

  const announcement = $derived(feedback === "done" ? copiedLabel : feedback === "failed" ? failedLabel : "");
  const shownLabel = $derived(feedback === "failed" ? failedLabel : label);

  onDestroy(() => {
    cycle += 1;
    if (timer !== null) clearTimeout(timer);
  });
</script>

<button
  type="button"
  class={cn("copy-button", className)}
  aria-label={shownLabel}
  data-app-tooltip={shownLabel}
  aria-busy={spinning || undefined}
  data-copy-feedback={feedback}
  {disabled}
  onclick={() => void copy()}
>{#if feedback === "done"}<Check size={14} aria-hidden="true" />{:else if feedback === "failed"}<CopyX size={14} aria-hidden="true" />{:else}<span class={cn("copy-button-spin", spinning && "copy-button-spin-active")}><Copy size={14} aria-hidden="true" /></span>{/if}</button>
<span class="sr-only" aria-live="polite">{announcement}</span>

<style>
  .copy-button { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--radius-floating-item); color: var(--muted-foreground); }
  .copy-button:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .copy-button:disabled { opacity: 0.4; }
  .copy-button[aria-busy="true"] { cursor: progress; }
  .copy-button[data-copy-feedback="failed"] { color: var(--destructive); }
  .copy-button-spin { display: inline-flex; }
  .copy-button-spin-active { animation: copy-button-spin 480ms ease-in-out infinite; }
  @keyframes copy-button-spin {
    to { transform: rotate(360deg); }
  }
  @media (prefers-reduced-motion: reduce) {
    .copy-button-spin-active { animation: none; }
  }
  @media (pointer: coarse) { .copy-button { width: 2.5rem; height: 2.5rem; } }
</style>
