<script lang="ts">
  import type { Snippet } from "svelte";
  import CornerDownLeft from "@lucide/svelte/icons/corner-down-left";
  import X from "@lucide/svelte/icons/x";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  /**
   * A name field used to create a project, a group, or a project view. Enter and the button after the field submit. The
   * picture of a project or group starts as the initials on an automatic color, so a name is all a new one needs.
   */
  let {
    name = $bindable(),
    leading = undefined,
    placeholder,
    mobileLayout = false,
    iconStrokeWidth,
    error = null,
    onSubmit,
    onCancel,
  }: {
    name: string;
    /** A control placed before the field, such as the type of a new view. */
    leading?: Snippet;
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

  const iconButtonClass = $derived(cn(
    "flex shrink-0 items-center justify-center text-popover-foreground",
    mobileLayout
      ? "min-h-12 min-w-12 rounded-xl active:bg-accent"
      : "size-(--panel-row-height) rounded-floating-item hover:bg-accent",
  ));

  function focusOnMount(node: HTMLInputElement): void {
    node.focus({ preventScroll: true });
  }
</script>

<form class={cn("flex flex-wrap gap-1", mobileLayout && "gap-2")} onsubmit={(event) => { event.preventDefault(); onSubmit(); }}>
  {@render leading?.()}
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
  <button
    type="submit"
    class={iconButtonClass}
    aria-label={t("common.save")}
    title={mobileLayout ? undefined : t("common.save")}
  >
    <CornerDownLeft size={mobileLayout ? 18 : 14} strokeWidth={iconStrokeWidth} aria-hidden="true" />
  </button>
  {#if onCancel}
    <button
      type="button"
      class={iconButtonClass}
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
