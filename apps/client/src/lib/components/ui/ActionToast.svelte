<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  const { t } = getLocalization();

  let {
    message,
    messageLang,
    messageDir,
    actionLabel,
    dismissLabel,
    variant = "default",
    stacked = false,
    anchored = false,
    wrap = false,
    controlsVisible = true,
    reserveActionLabel,
    onAction,
    onDismiss,
    durationMs,
    class: className = "",
  }: {
    message: string;
    /** The language of `message` when it differs from the interface language. */
    messageLang?: string;
    /** The direction of `message`, isolated so it stays at the toast's start. */
    messageDir?: "ltr" | "rtl";
    actionLabel?: string;
    dismissLabel?: string;
    variant?: "default" | "success" | "error";
    stacked?: boolean;
    /** Leave placement to the parent instead of floating above the viewport's bottom edge. */
    anchored?: boolean;
    /** Wrap a long message onto more lines instead of truncating it. */
    wrap?: boolean;
    controlsVisible?: boolean;
    reserveActionLabel?: string;
    onAction?: () => void | Promise<void>;
    onDismiss: () => void;
    /** Hides the toast through `onDismiss` after this long, with a bar along its bottom edge that shrinks meanwhile. */
    durationMs?: number;
    /** Extra classes for the toast surface, such as a width cap inside an anchored container. */
    class?: string;
  } = $props();

  const toastVariantClass = $derived(
    variant === "success"
      ? "border-action-confirm/45 bg-action-confirm text-action-confirm-foreground"
      : variant === "error"
        ? "border-destructive/45 bg-destructive text-destructive-foreground"
      : "border-border bg-popover text-popover-foreground",
  );

  const actionButtonClass = $derived(
    variant === "success"
      ? "rounded-sm px-2 py-1 text-[0.8rem] font-medium text-action-confirm-foreground underline decoration-action-confirm-foreground/50 underline-offset-2 transition-colors hover:bg-white/15 hover:no-underline focus:outline-none focus:ring-1 focus:ring-action-confirm-foreground/70"
      : variant === "error"
        ? "rounded-sm px-2 py-1 text-[0.8rem] font-medium text-destructive-foreground underline decoration-destructive-foreground/50 underline-offset-2 transition-colors hover:bg-white/15 hover:no-underline focus:outline-none focus:ring-1 focus:ring-destructive-foreground/70"
      : "rounded-sm px-2 py-1 text-[0.8rem] font-medium text-popover-foreground underline decoration-popover-foreground/40 underline-offset-2 transition-colors hover:bg-accent hover:text-accent-foreground hover:no-underline focus:outline-none focus:ring-1 focus:ring-ring",
  );

  const dismissButtonClass = $derived(
    variant === "success"
      ? "flex h-7 w-7 items-center justify-center rounded-sm text-action-confirm-foreground/75 transition-colors hover:bg-white/15 hover:text-action-confirm-foreground focus:outline-none focus:ring-1 focus:ring-action-confirm-foreground/70"
      : variant === "error"
        ? "flex h-7 w-7 items-center justify-center rounded-sm text-destructive-foreground/75 transition-colors hover:bg-white/15 hover:text-destructive-foreground focus:outline-none focus:ring-1 focus:ring-destructive-foreground/70"
      : "flex h-7 w-7 items-center justify-center rounded-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring",
  );

  const reservedActionLabel = $derived(reserveActionLabel ?? actionLabel);
  const viewportBottom = $derived(
    stacked
      ? "calc(var(--keyboard-inset) + var(--safe-area-bottom) + var(--mobile-bottom-chrome-h) + 4rem)"
      : "calc(var(--keyboard-inset) + var(--safe-area-bottom) + var(--mobile-bottom-chrome-h) + 1rem)",
  );

  $effect(() => {
    if (durationMs === undefined) return;
    const dismiss = onDismiss;
    const timer = setTimeout(dismiss, durationMs);
    return () => clearTimeout(timer);
  });
</script>

<div
  role="status"
  aria-live="polite"
  style:bottom={anchored ? undefined : viewportBottom}
  class={cn(
    "z-70 flex w-[min(22rem,calc(100vw-2rem))] items-center gap-3 rounded-floating border px-3 py-2 text-[0.866667rem] shadow-floating",
    !anchored && "fixed left-1/2 -translate-x-1/2",
    durationMs !== undefined && "overflow-hidden",
    durationMs !== undefined && anchored && "relative",
    toastVariantClass,
    className,
  )}
>
  <span class={cn("min-w-0 flex-1", wrap ? "text-pretty" : "truncate")}><span lang={messageLang} dir={messageDir}>{message}</span></span>
  {#if controlsVisible && actionLabel && onAction}
    <button
      type="button"
      class={actionButtonClass}
      onclick={() => {
        void onAction();
      }}
    >
      {actionLabel}
    </button>
  {:else if reservedActionLabel}
    <span class={cn(actionButtonClass, "invisible pointer-events-none select-none")} aria-hidden="true">
      {reservedActionLabel}
    </span>
  {/if}
  {#if controlsVisible}
    <button
      type="button"
      class={dismissButtonClass}
      onclick={onDismiss}
    >
      <span class="sr-only">{dismissLabel ?? t("common.dismissNotification")}</span>
      <X size={14} strokeWidth={2} aria-hidden="true" />
    </button>
  {:else}
    <span class={cn(dismissButtonClass, "invisible pointer-events-none select-none")} aria-hidden="true">
      <X size={14} strokeWidth={2} aria-hidden="true" />
    </span>
  {/if}
  {#if durationMs !== undefined}
    <span
      class="toast-countdown pointer-events-none absolute inset-x-0 bottom-0 h-0.5 origin-left bg-current opacity-35"
      style:animation-duration={`${durationMs}ms`}
      aria-hidden="true"
    ></span>
  {/if}
</div>

<style>
  .toast-countdown {
    animation-name: toast-countdown;
    animation-timing-function: linear;
    animation-fill-mode: forwards;
  }

  @keyframes toast-countdown {
    from { transform: scaleX(1); }
    to { transform: scaleX(0); }
  }

  /* Without motion a still bar would read as time that never runs out, so it hides. */
  @media (prefers-reduced-motion: reduce) {
    .toast-countdown { display: none; }
  }
</style>
