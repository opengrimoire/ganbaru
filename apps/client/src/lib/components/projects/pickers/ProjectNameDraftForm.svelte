<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  /**
   * A name field used to create a project or a group. Enter submits; there is no save button. The picture starts as
   * the initials on an automatic color, so a name is all a new project or group needs.
   */
  let {
    name = $bindable(),
    placeholder,
    mobileLayout = false,
    iconStrokeWidth,
    error = null,
    onSubmit,
    onCancel,
  }: {
    name: string;
    /** A message about the current name, shown under the field; submitting is left to the host to refuse. */
    error?: string | null;
    placeholder: string;
    mobileLayout?: boolean;
    iconStrokeWidth?: number;
    onSubmit: () => void;
    /** Shows a cancel button when given. */
    onCancel?: () => void;
  } = $props();

  const { t } = getLocalization();
  const errorId = $props.id();

  function focusOnMount(node: HTMLInputElement): void {
    node.focus({ preventScroll: true });
  }
</script>

<form class={cn("flex flex-wrap gap-1", mobileLayout && "gap-2")} onsubmit={(event) => { event.preventDefault(); onSubmit(); }}>
  <input
    bind:value={name}
    {@attach focusOnMount}
    {placeholder}
    enterkeyhint="done"
    aria-invalid={error ? "true" : undefined}
    aria-describedby={error ? errorId : undefined}
    class={cn(
      "field min-w-0 flex-1 text-popover-foreground",
      mobileLayout && "min-h-12 rounded-xl px-3 text-base",
    )}
  />
  {#if onCancel}
    <button
      type="button"
      class={cn(
        "flex shrink-0 items-center justify-center text-popover-foreground",
        mobileLayout
          ? "min-h-12 min-w-12 rounded-xl active:bg-accent"
          : "size-(--panel-row-height) rounded-floating-item hover:bg-accent",
      )}
      aria-label={t("common.cancel")}
      title={mobileLayout ? undefined : t("common.cancel")}
      onclick={onCancel}
    >
      <X size={mobileLayout ? 18 : 14} strokeWidth={iconStrokeWidth} aria-hidden="true" />
    </button>
  {/if}
  {#if error}
    <p id={errorId} class={cn("basis-full px-1 text-xs text-destructive", mobileLayout && "text-sm")} role="alert">{error}</p>
  {/if}
</form>
