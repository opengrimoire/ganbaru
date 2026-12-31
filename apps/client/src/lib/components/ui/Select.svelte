<script lang="ts">
  import { flushSync, tick, type Snippet } from "svelte";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Check from "@lucide/svelte/icons/check";
  import CircleQuestionMark from "@lucide/svelte/icons/circle-question-mark";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import { cn } from "$lib/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalKeyboardLayer } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import { portal } from "$lib/utils/portal";
  import { trackOutsideScroll } from "$lib/utils/outside-scroll";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import ResetButton from "./ResetButton.svelte";
  import ShortcutDescription from "./ShortcutDescription.svelte";
  import TapTooltip from "./TapTooltip.svelte";
  import { TAP_EXPLANATION_VISIBLE_MS } from "./tooltip";
  import {
    measureNaturalWidth,
    type SelectPopoverGeometry,
    type SelectPopoverHorizontalAlign,
  } from "$lib/utils/select-popover-position";
  import { placeSelectPopover } from "$lib/utils/select-popover-placement";

  interface Option {
    value: string;
    label: string;
    summary?: string;
    /** Explains the option in a tooltip on a small help icon after its label, for a choice whose name alone is not enough. On a phone, a tap on the icon shows it and chooses nothing. */
    help?: string;
    /** Says what choosing the option does, on its own wrapping line under the label in the menu. */
    description?: string;
    /** Keep unavailable choices visible without allowing selection. */
    disabled?: boolean;
    /**
     * Dims the option and refuses it like `disabled`, but keeps it reachable and gives this reason in a tooltip: on
     * hover or keyboard focus, or on a tap on a phone.
     */
    unavailableReason?: string;
    /** Optional inline style applied to the option label (e.g. for font previews). */
    style?: string;
    /** Short count shown in a pill after the label, such as items waiting in a section. */
    badge?: string;
  }

  let {
    value,
    selected,
    options,
    onChange,
    label,
    description,
    descriptionShortcuts = [],
    ariaLabel,
    canReset = false,
    onReset,
    inline = false,
    showSelectedSummary = true,
    showSelectedBadge = true,
    showActiveCheck = true,
    alignOptionSummaryEnd = false,
    popoverAlign = "start",
    popoverBoundaryElement = null,
    disabled = false,
    unavailable = false,
    appearance = "default",
    class: className = "",
    triggerLabel,
    leading,
    searchPlaceholder,
    searchValue = "",
    onSearchChange,
    emptyLabel,
    contentAlign = "end",
    triggerProps = {},
    textSize = "compact",
    textWeight = "medium",
    onOpen,
    optionKeys,
  }: {
    value: string;
    /**
     * The chosen values of a control that takes several. The menu then stays open, `onChange` gets the option to turn
     * on or off, and the trigger needs a `triggerLabel`.
     */
    selected?: ReadonlySet<string>;
    options: readonly Option[];
    onChange: (value: string) => void;
    label?: string;
    description?: string;
    descriptionShortcuts?: readonly string[];
    ariaLabel?: string;
    canReset?: boolean;
    onReset?: () => void;
    inline?: boolean;
    showSelectedSummary?: boolean;
    /** Shows the selected option's badge in the trigger as well as in the menu. */
    showSelectedBadge?: boolean;
    showActiveCheck?: boolean;
    alignOptionSummaryEnd?: boolean;
    popoverAlign?: SelectPopoverHorizontalAlign;
    popoverBoundaryElement?: HTMLElement | null;
    disabled?: boolean;
    /** Keeps the final look of a control whose behavior is not implemented yet; see `control-unavailable`. */
    unavailable?: boolean;
    /** `soft` is a filled secondary button with its label and chevron centered, like panel footer actions. `text` shows the value as underlined text in the surrounding font, for a choice inside a sentence or heading. */
    appearance?: "default" | "quiet" | "soft" | "text";
    class?: string;
    /** Label for an action picker that does not retain a selected value. */
    triggerLabel?: string;
    /** Optional visual shared by the selected value and each menu option. */
    leading?: Snippet<[string]>;
    /** Enables a search field inside the floating menu. */
    searchPlaceholder?: string;
    searchValue?: string;
    /** Supply this for bounded or asynchronous searches owned by the caller. */
    onSearchChange?: (query: string) => void;
    emptyLabel?: string;
    contentAlign?: "start" | "end";
    /** Native trigger metadata and focus/navigation handlers for labels and editable grids. */
    triggerProps?: Omit<HTMLButtonAttributes, "children" | "onclick" | "class" | "disabled">;
    /** Text size of the trigger and menu: compact for settings controls, collection to match collection tables and panels. */
    /** `inherit` takes the font size of the surrounding element, for a trigger sized like its neighbors. */
    textSize?: "compact" | "collection" | "inherit";
    /** Weight of the trigger value: medium for settings controls, normal when it continues a sentence-like label row. */
    textWeight?: "medium" | "normal";
    /** Runs as the menu opens, for options the caller refreshes on demand. */
    onOpen?: () => void;
    /** Maps an unmodified key to the option it picks while the menu is open, matching shortcuts shown in summaries. */
    optionKeys?: Readonly<Record<string, string>>;
  } = $props();

  const { t } = getLocalization();
  const viewport = getViewport();
  const touch = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const textClass = $derived(textSize === "collection" ? "text-collection" : textSize === "inherit" ? "" : "text-[0.8rem]");

  const ESTIMATED_DROPDOWN_HEIGHT = 240;
  const DEFAULT_POPOVER_GEOMETRY: SelectPopoverGeometry = {
    top: 0,
    left: 0,
    width: null,
    minWidth: 0,
    maxWidth: 0,
    maxHeight: 0,
    placement: "below",
  };

  let open = $state(false);
  let triggerEl: HTMLButtonElement | undefined = $state();
  let popoverEl: HTMLDivElement | undefined = $state();
  let scrollEl: HTMLDivElement | undefined = $state();
  let popoverGeometry = $state<SelectPopoverGeometry>(DEFAULT_POPOVER_GEOMETRY);
  let popoverReady = $state(false);
  /** What a tap asked about: the reason of an unavailable option, or the help of any option. */
  let explained = $state<{ anchor: HTMLElement; text: string; visibleMs?: number } | null>(null);

  const menuId = $props.id();
  let localSearch = $state("");
  const query = $derived(onSearchChange ? searchValue : localSearch);
  const visibleOptions = $derived(onSearchChange || !searchPlaceholder
    ? options
    : options.filter((option) => `${option.label} ${option.summary ?? ""}`.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())));
  const current = $derived(options.find((o) => o.value === value));

  function computePosition() {
    if (!triggerEl) return;
    popoverGeometry = placeSelectPopover({
      trigger: triggerEl,
      popover: popoverEl,
      boundary: popoverBoundaryElement
        ?? triggerEl.closest<HTMLElement>("[data-settings-content]")
        ?? triggerEl.closest<HTMLElement>("[data-settings-modal-panel]"),
      contentHeight: popoverEl ? popoverEl.offsetHeight - (scrollEl?.clientHeight ?? 0) + (scrollEl?.scrollHeight ?? 0) : ESTIMATED_DROPDOWN_HEIGHT,
      contentWidth: popoverEl ? measureNaturalWidth(popoverEl) : undefined,
      horizontalAlign: popoverAlign,
    });
    popoverReady = true;
  }

  function popoverStyle(): string {
    if (!popoverReady) {
      return "top: 0px; left: 0px; min-width: max-content; max-width: max-content; max-height: none; visibility: hidden;";
    }
    const width = popoverGeometry.width === null ? "" : ` width: ${popoverGeometry.width}px;`;
    return `top: ${popoverGeometry.top}px; left: ${popoverGeometry.left}px;${width} min-width: ${popoverGeometry.minWidth}px; max-width: ${popoverGeometry.maxWidth}px; max-height: ${popoverGeometry.maxHeight}px; visibility: visible;`;
  }

  /** Open the menu without moving the surrounding scroll position. */
  async function toggle(): Promise<void> {
    if (disabled || unavailable) return;
    if (open) {
      open = false;
      return;
    }
    popoverReady = false;
    open = true;
    onOpen?.();
    await tick();
    computePosition();
    await tick();
    if (!open) return;
    const focusTarget = searchPlaceholder
      ? popoverEl?.querySelector<HTMLInputElement>("input")
      : popoverEl?.querySelector<HTMLButtonElement>('[aria-selected="true"]:not(:disabled)')
        ?? popoverEl?.querySelector<HTMLButtonElement>('[role="option"]:not(:disabled)');
    focusTarget?.focus({ preventScroll: true });
  }

  /** Select a value and return keyboard focus to its trigger. */
  function select(next: string): void {
    const option = options.find((candidate) => candidate.value === next);
    if (disabled || option?.disabled || option?.unavailableReason) return;
    onChange(next);
    if (selected) return;
    open = false;
    triggerEl?.focus({ preventScroll: true });
  }

  /** Select a pressed option. On touch, a press on its help icon or on an option that cannot be selected explains it. */
  function press(option: Option, anchor: HTMLElement, target: EventTarget | null): void {
    const helpIcon = touch && target instanceof Element ? target.closest<HTMLElement>("[data-option-help]") : null;
    if (helpIcon && option.help) {
      explained = { anchor: helpIcon, text: option.help, visibleMs: TAP_EXPLANATION_VISIBLE_MS };
      return;
    }
    if (option.unavailableReason) {
      if (touch) explained = { anchor, text: option.unavailableReason };
      return;
    }
    select(option.value);
    // WebKit does not focus a pressed button, and the open menu needs the focus for its keys.
    if (selected && !popoverEl?.contains(document.activeElement)) anchor.focus({ preventScroll: true });
  }

  /** Keep menu navigation and dismissal local to the open control. */
  function handleKeydown(e: KeyboardEvent): void {
    if (!open || !(e.target instanceof Node)) return;
    if (!popoverEl?.contains(e.target) && !triggerEl?.contains(e.target)) return;
    if (e.key === "Escape" || e.key === "Tab") {
      // Both keys only close the menu and return focus to the trigger, so neither the browser
      // nor a surrounding modal trap moves focus while the layer still owns the keyboard.
      e.preventDefault();
      e.stopPropagation();
      flushSync(() => { open = false; });
      triggerEl?.focus({ preventScroll: true });
      return;
    }
    const keyedOption = optionKeys?.[e.key];
    if (keyedOption !== undefined && !e.ctrlKey && !e.metaKey && !e.altKey && !(e.target instanceof HTMLInputElement)) {
      e.preventDefault();
      e.stopPropagation();
      select(keyedOption);
      return;
    }
    const buttons = [...(popoverEl?.querySelectorAll<HTMLButtonElement>('[role="option"]:not(:disabled)') ?? [])];
    const index = buttons.findIndex((button) => button === document.activeElement);
    const inSearch = e.target instanceof HTMLInputElement;
    if (inSearch && (e.key === "Home" || e.key === "End")) return;
    if (e.key === "Enter" && inSearch) {
      e.preventDefault();
      e.stopPropagation();
      buttons.find((button) => button.getAttribute("aria-disabled") !== "true")?.click();
      return;
    }
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
    e.preventDefault();
    e.stopPropagation();
    if (buttons.length === 0) return;
    const next = e.key === "Home" ? 0
      : e.key === "End" ? buttons.length - 1
      : e.key === "ArrowDown" ? (index + 1) % buttons.length
      : (index <= 0 ? buttons.length : index) - 1;
    buttons[next]?.focus({ preventScroll: true });
    const button = buttons[next];
    if (button && scrollEl) {
      const top = button.offsetTop - scrollEl.offsetTop;
      const bottom = top + button.offsetHeight;
      if (top < scrollEl.scrollTop) scrollEl.scrollTop = Math.max(0, top);
      else if (bottom > scrollEl.scrollTop + scrollEl.clientHeight) {
        scrollEl.scrollTop = bottom - scrollEl.clientHeight;
      }
    }
  }

  $effect(() => {
    if (!open) return;
    visibleOptions;
    // The trigger can move on every frame of the soft keyboard's slide.
    viewport.visibleBottom;
    void tick().then(() => { if (open) computePosition(); });
  });

  $effect(() => {
    if (!open) return;
    function handleClickOutside(e: MouseEvent) {
      const target = e.target;
      if (!(target instanceof Node)) return;
      if (triggerEl?.contains(target)) return;
      if (popoverEl?.contains(target)) return;
      open = false;
    }
    function handleResize() {
      computePosition();
    }
    // The open menu owns the keyboard as its own layer, so it keeps working inside modal dialogs.
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    window.addEventListener("mousedown", handleClickOutside, true);
    const stopScrollTracking = trackOutsideScroll({
      isInside: (node) => popoverEl?.contains(node) ?? false,
      onUserScroll: () => { open = false; },
      onLayoutScroll: computePosition,
    });
    window.addEventListener("resize", handleResize);
    return () => {
      deactivateKeyboard();
      window.removeEventListener("mousedown", handleClickOutside, true);
      stopScrollTracking();
      window.removeEventListener("resize", handleResize);
      explained = null;
    };
  });
</script>


{#snippet optionBadge(badge: string)}
  <span class="shrink-0 rounded-full bg-secondary px-1.5 text-[0.65rem] font-semibold leading-4 tabular-nums text-secondary-foreground">{badge}</span>
{/snippet}

{#snippet selectControl()}
  <div class={cn(appearance === "text" ? "relative inline-block min-w-0 max-w-full" : "relative min-w-0 w-44 max-[480px]:flex-1", className)}>
    <button
      bind:this={triggerEl}
      {...triggerProps}
      type="button"
      {disabled}
      onclick={toggle}
      onkeydown={(event) => {
        if (!open && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
          event.preventDefault();
          void toggle();
        }
        triggerProps.onkeydown?.(event);
      }}
      aria-haspopup={searchPlaceholder ? "dialog" : "listbox"}
      aria-expanded={open}
      aria-controls={open ? menuId : undefined}
      aria-disabled={unavailable ? "true" : undefined}
      aria-label={ariaLabel ?? label}
      class={appearance === "text"
        ? cn(
          "inline max-w-full rounded-sm text-inherit underline decoration-1 underline-offset-4 transition-[text-decoration-thickness] hover:decoration-2 disabled:cursor-not-allowed",
          unavailable && "control-unavailable",
        )
        : cn(
          "flex h-(--control-height) w-full max-w-full items-center gap-2 rounded-md text-foreground transition-colors disabled:cursor-not-allowed max-[480px]:w-full",
          textWeight === "medium" ? "font-medium" : "font-normal",
          unavailable && "control-unavailable",
          textClass,
          appearance === "soft"
            ? "h-8 justify-center rounded-lg bg-secondary px-2.5 hover:bg-accent disabled:opacity-45 disabled:hover:bg-secondary"
            : appearance === "quiet"
            ? "justify-end px-1.5 hover:bg-accent/60 disabled:opacity-45 disabled:hover:bg-transparent"
            : "justify-between border border-border bg-transparent px-2.5 hover:bg-accent disabled:hover:bg-transparent",
        )}
    >
      {#if appearance === "text"}
        <span style={current?.style}>{triggerLabel ?? current?.label ?? value}</span>
      {:else}
        <span class={cn("flex min-w-0 items-center gap-1.5", appearance === "soft" ? "flex-initial" : "flex-1", appearance === "quiet" && contentAlign === "end" && "justify-end text-right")}>
          {#if leading && current}{@render leading(current.value)}{/if}
          <span class="truncate" style={current?.style}>{triggerLabel ?? current?.label ?? value}</span>
          {#if showSelectedBadge && current?.badge}{@render optionBadge(current.badge)}{/if}
          {#if showSelectedSummary && current?.summary}
            <span class="shrink-0 text-[0.733333rem] text-muted-foreground">{current.summary}</span>
          {/if}
        </span>
        <ChevronDown
          size={13}
          strokeWidth={2}
          class={cn("shrink-0 text-muted-foreground transition-transform", open && "rotate-180")}
        />
      {/if}
    </button>
    {#if open}
      <div
        bind:this={popoverEl}
        use:portal={triggerEl?.closest<HTMLElement>("[data-floating-root]") ?? "body"}
        id={menuId}
        role={searchPlaceholder ? "dialog" : "listbox"}
        aria-multiselectable={selected && !searchPlaceholder ? "true" : undefined}
        aria-label={ariaLabel ?? label}
        data-app-floating-surface
        class="surface-floating fixed z-80 flex flex-col overflow-hidden"
        style={popoverStyle()}
      >
        {#if searchPlaceholder}
          <input
            value={query}
            aria-label={searchPlaceholder}
            placeholder={searchPlaceholder}
            class="field-bare min-h-9 w-full flex-none border-b border-border px-3"
            oninput={(event) => {
              localSearch = event.currentTarget.value;
              onSearchChange?.(event.currentTarget.value);
            }}
          />
        {/if}
        <div bind:this={scrollEl} use:scrollEdgeFadeAction class="surface-floating-body min-h-0 overflow-x-hidden overflow-y-auto" role={searchPlaceholder ? "listbox" : undefined} aria-multiselectable={selected && searchPlaceholder ? "true" : undefined} aria-label={searchPlaceholder ? (ariaLabel ?? label) : undefined}>
        {#each visibleOptions as option (option.value)}
          {@const isActive = selected ? selected.has(option.value) : option.value === value}
          {@const reason = option.unavailableReason}
          <button
            type="button"
            role="option"
            aria-selected={isActive}
            disabled={option.disabled}
            aria-disabled={reason ? "true" : undefined}
            aria-describedby={reason ? `${menuId}-reason-${option.value}` : undefined}
            data-app-tooltip={touch ? undefined : reason}
            data-app-tooltip-disabled={touch && reason ? "true" : undefined}
            data-app-tooltip-keep-on-click={reason ? "true" : undefined}
            onclick={(event) => press(option, event.currentTarget, event.target)}
            class={cn("menu-item justify-between gap-3", reason && "focus-visible:bg-accent")}
          >
            <span
              class={cn(
                "min-w-0 flex-1",
                alignOptionSummaryEnd
                  ? "grid grid-cols-[minmax(max-content,1fr)_max-content] items-center gap-4"
                  : option.description
                    ? "grid gap-0.5 py-0.5"
                    : "flex items-center gap-1.5",
              )}
            >
              <span class="flex min-w-0 items-center gap-1.5">
                {#if leading}{@render leading(option.value)}{/if}
                <span class="truncate" style={option.style}>{option.label}</span>{#if option.help}<span class={cn("shrink-0 text-muted-foreground", touch ? "-my-3 -ms-3 grid size-11 place-items-center" : "inline-flex")} role="img" aria-label={option.help} data-option-help data-app-tooltip={touch ? undefined : option.help} data-app-tooltip-disabled={touch ? "true" : undefined}><CircleQuestionMark size={13} strokeWidth={1.8} aria-hidden="true" /></span>{/if}{#if option.badge}{@render optionBadge(option.badge)}{/if}
              </span>
              {#if option.summary && alignOptionSummaryEnd}
                <!-- The active check sits just before an end-aligned summary, which stays flush with the edge. -->
                <span class="flex min-w-0 items-center gap-1.5 justify-self-end">
                  {#if showActiveCheck && isActive}<Check size={12} strokeWidth={2.5} class="shrink-0" />{/if}
                  <!-- An unavailable option keeps its reason as the only tooltip, and its summary takes the dimmed color. -->
                  <span class={cn("max-w-72 truncate text-panel-detail", !reason && "text-muted-foreground")} title={reason ? undefined : option.summary}>{option.summary}</span>
                </span>
              {:else if option.summary}
                <span class={cn("max-w-72 truncate justify-self-end text-panel-detail", !reason && "text-muted-foreground")} title={reason ? undefined : option.summary}>{option.summary}</span>
              {/if}
              {#if option.description}<span class="max-w-72 text-panel-detail wrap-anywhere text-muted-foreground">{option.description}</span>{/if}
            </span>
            {#if showActiveCheck && isActive && !(option.summary && alignOptionSummaryEnd)}
              <Check size={12} strokeWidth={2.5} class="shrink-0" />
            {/if}
          </button>
          {#if reason}<span id="{menuId}-reason-{option.value}" hidden>{reason}</span>{/if}
        {:else}
          {#if emptyLabel}<p class="px-2 py-1.5 text-muted-foreground">{emptyLabel}</p>{/if}
        {/each}
        </div>
      </div>
    {/if}
    {#if explained}
      <TapTooltip anchor={explained.anchor} text={explained.text} visibleMs={explained.visibleMs} onClose={() => { explained = null; }} />
    {/if}
  </div>
{/snippet}

{#if inline}
  {@render selectControl()}
{:else}
  <div class="flex items-center justify-between gap-4 px-1 py-1 max-[480px]:flex-col max-[480px]:items-stretch max-[480px]:gap-2">
    {#if label}
      <div class="min-w-0 flex-1">
        <div class="text-[0.866667rem] text-foreground">{label}</div>
        {#if descriptionShortcuts.length > 0}
          <ShortcutDescription shortcuts={descriptionShortcuts} />
        {:else if description}
          <div class="mt-0.5 text-[0.8rem] text-muted-foreground">{description}</div>
        {/if}
      </div>
    {/if}
    <div class="flex items-center justify-end gap-1.5 max-[480px]:justify-between">
      {@render selectControl()}
      {#if onReset}
        <ResetButton {canReset} {onReset} />
      {/if}
    </div>
  </div>
{/if}
