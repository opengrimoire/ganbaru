<script lang="ts">
  import { onMount, tick } from "svelte";
  import AlertTriangle from "@lucide/svelte/icons/triangle-alert";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Search from "@lucide/svelte/icons/search";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import { presetDisplayName } from "$lib/music/soundscape/presets";
  import { soundChoicesEqual, type MusicSoundChoice } from "$lib/music/sound-choice";
  import { OPENING_MAY_FOCUS_TEXT } from "$lib/mobile/keyboard";
  import { getSoundscapeStore } from "$lib/stores/soundscape.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { cn } from "$lib/utils";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import type { SelectPopoverGeometry } from "$lib/utils/select-popover-position";
  import { placeSelectPopover } from "$lib/utils/select-popover-placement";
  import AudioLinesXIcon from "./AudioLinesXIcon.svelte";
  import MusicSoundscapeIcon from "./MusicSoundscapeIcon.svelte";

  let {
    value,
    onChange,
    label,
    disabled = false,
    class: className = "",
    triggerClass = "",
  }: {
    value: MusicSoundChoice;
    onChange: (choice: MusicSoundChoice) => void;
    label: string;
    disabled?: boolean;
    class?: string;
    /** Classes merged into the trigger so a host surface can match its own controls. */
    triggerClass?: string;
  } = $props();

  const localization = getLocalization();
  const viewport = getViewport();
  const { t } = localization;
  const soundscape = getSoundscapeStore();
  const id = $props.id();
  const POPOVER_WIDTH_PX = FLOATING_WIDTH.lg;
  const POPOVER_MAX_HEIGHT_PX = 520;
  let open = $state(false);
  let search = $state("");
  let trigger = $state<HTMLButtonElement | null>(null);
  let popover = $state<HTMLDivElement | null>(null);
  let searchInput = $state<HTMLInputElement | null>(null);
  let geometry = $state<SelectPopoverGeometry | null>(null);

  onMount(() => { void soundscape.ensureCatalog(); });

  const loading = $derived(soundscape.loading && soundscape.definitions.length === 0);
  const selectedPreset = $derived(value.kind === "preset" ? soundscape.presets.find((entry) => entry.id === value.presetId) ?? null : null);
  const missing = $derived(!loading && value.kind === "preset" && (!selectedPreset || !soundscape.presetIsPlayable(selectedPreset)));
  /** Silence means no preset, so it also covers a stored pause and picking it stores no preset. */
  const silent = $derived(value.kind !== "preset");
  const query = $derived(search.trim().toLocaleLowerCase());
  const presets = $derived(soundscape.presets.filter((preset) => matches(presetDisplayName(preset, t))));

  function presetChoice(presetId: string): MusicSoundChoice {
    return { kind: "preset", presetId };
  }

  function matches(name: string): boolean {
    return !query || name.toLocaleLowerCase().includes(query);
  }

  async function toggle(): Promise<void> {
    if (disabled || loading) return;
    if (open) {
      close();
      return;
    }
    open = true;
    geometry = null;
    await tick();
    if (!open) return;
    position();
    if (OPENING_MAY_FOCUS_TEXT) searchInput?.focus({ preventScroll: true });
  }

  function close(restoreFocus = false): void {
    open = false;
    search = "";
    if (restoreFocus && trigger?.isConnected) queueMicrotask(() => trigger?.focus({ preventScroll: true }));
  }

  function choose(choice: MusicSoundChoice): void {
    if (disabled || loading) return;
    if (!soundChoicesEqual(choice, value)) onChange(choice);
    close(true);
  }

  /** Match the playlist chooser's width and keep the menu within the viewport. */
  function position(): void {
    if (!trigger) return;
    geometry = placeSelectPopover({
      trigger,
      popover: popover ?? undefined,
      contentHeight: Math.min(popover?.scrollHeight ?? POPOVER_MAX_HEIGHT_PX, POPOVER_MAX_HEIGHT_PX),
      contentWidth: POPOVER_WIDTH_PX,
      horizontalAlign: "end",
    });
  }

  function popoverStyle(): string {
    if (!geometry) return "visibility:hidden;top:0;left:0";
    return `top:${geometry.top}px;left:${geometry.left}px;width:${geometry.width ?? POPOVER_WIDTH_PX}px;max-width:${geometry.maxWidth}px;max-height:${Math.min(geometry.maxHeight, POPOVER_MAX_HEIGHT_PX)}px`;
  }

  function handlePopoverFocusOut(event: FocusEvent): void {
    const next = event.relatedTarget;
    if (!(next instanceof Node) || popover?.contains(next) || trigger?.contains(next)) return;
    close();
  }

  /** Navigate options without letting Escape close the parent surface. */
  function handleKeydown(event: KeyboardEvent): void {
    if (!(event.target instanceof Node) || (!popover?.contains(event.target) && !trigger?.contains(event.target))) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close(true);
      return;
    }
    const options = [...(popover?.querySelectorAll<HTMLButtonElement>('[role="option"]') ?? [])];
    if (event.target === searchInput && event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      options[0]?.click();
      return;
    }
    if (event.target === searchInput && (event.key === "Home" || event.key === "End")) return;
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key) || options.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    const index = options.findIndex((option) => option === document.activeElement);
    const next = event.key === "Home" ? 0 : event.key === "End" ? options.length - 1
      : event.key === "ArrowDown" ? (index + 1) % options.length
      : (index <= 0 ? options.length : index) - 1;
    options[next]?.focus({ preventScroll: true });
  }

  $effect(() => {
    if (!open) return;
    // The trigger can move on every frame of the soft keyboard's slide.
    viewport.visibleBottom;
    void tick().then(() => { if (open) position(); });
  });

  $effect(() => {
    if (!open) return;
    const pointer = (event: PointerEvent) => {
      if (!(event.target instanceof Node)) return;
      if (!trigger?.contains(event.target) && !popover?.contains(event.target)) close();
    };
    const scroll = (event: Event) => {
      if (event.target instanceof Node && !popover?.contains(event.target)) position();
    };
    window.addEventListener("pointerdown", pointer, true);
    window.addEventListener("keydown", handleKeydown, true);
    window.addEventListener("resize", position);
    window.addEventListener("scroll", scroll, true);
    return () => {
      window.removeEventListener("pointerdown", pointer, true);
      window.removeEventListener("keydown", handleKeydown, true);
      window.removeEventListener("resize", position);
      window.removeEventListener("scroll", scroll, true);
    };
  });
</script>

<div class={cn("min-w-0", className)}>
  <button
    bind:this={trigger}
    type="button"
    disabled={disabled || loading}
    onclick={() => { void toggle(); }}
    onkeydown={(event) => {
      if (!open && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
        event.preventDefault();
        void toggle();
      }
    }}
    aria-haspopup="dialog"
    aria-expanded={open}
    aria-controls={open ? id : undefined}
    aria-label={label}
    class={cn(
      "flex h-(--control-height) w-full min-w-0 items-center gap-2 rounded-md border border-border bg-card px-2.5 text-left text-[0.8rem] font-medium text-foreground transition-colors hover:bg-accent disabled:cursor-not-allowed disabled:hover:bg-card dark:bg-transparent dark:disabled:hover:bg-transparent",
      triggerClass,
      missing && "text-warning-foreground ring-1 ring-warning/55",
    )}
  >
    {#if missing}<AlertTriangle size={14} class="shrink-0 text-muted-foreground" />
    {:else if selectedPreset}<span class="grid size-3.5 shrink-0 place-items-center text-muted-foreground"><MusicSoundscapeIcon icon={selectedPreset.icon} size={14} /></span>
    {:else}<AudioLinesXIcon size={14} strokeWidth={1.5} class="shrink-0 text-muted-foreground" />{/if}
    <span class="min-w-0 flex-1 truncate">
      {#if loading}<Loading layout="inline" label={t("music.soundscape.title")} />
      {:else if missing}{t("music.soundscape.choice.missing")}
      {:else if selectedPreset}{presetDisplayName(selectedPreset, t)}
      {:else}{t("common.none")}{/if}
    </span>
    <ChevronDown size={13} strokeWidth={2} class={cn("shrink-0 text-muted-foreground transition-transform", open && "rotate-180")} />
  </button>
</div>

{#if open}
  <div
    use:portal={trigger?.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    bind:this={popover}
    role="dialog"
    {id}
    tabindex="-1"
    data-app-floating-surface
    aria-label={label}
    onfocusout={handlePopoverFocusOut}
    style={popoverStyle()}
    class="surface-floating fixed z-80 flex min-h-0 flex-col overflow-hidden"
  >
    <div class="shrink-0 px-1.5 pt-1.5">
      <label class="field flex items-center gap-1.5">
        <Search size={13} strokeWidth={1.5} class="shrink-0 text-muted-foreground" />
        <input bind:this={searchInput} bind:value={search} type="search" aria-label={t("music.soundscape.choice.search")} class="field-bare" placeholder={t("music.soundscape.choice.search")} />
      </label>
    </div>
    <div use:scrollEdgeFadeAction class="surface-floating-body min-h-0 flex-1 overflow-y-auto overscroll-contain" data-music-scrollable="true">
      <div role="listbox" aria-label={label}>
        {#if !query}
          <button type="button" role="option" aria-selected={silent} onclick={() => choose({ kind: "keep" })} class="menu-item">
            <AudioLinesXIcon size={15} strokeWidth={1.75} />
            <span class="min-w-0 flex-1 truncate font-medium">{t("common.none")}</span>
            {#if silent}<Check size={14} />{/if}
          </button>
        {/if}
        {#if presets.length > 0}
          {#each presets as preset (preset.id)}
            {@const choice = presetChoice(preset.id)}
            {@const selected = soundChoicesEqual(choice, value)}
            {@const playable = soundscape.presetIsPlayable(preset)}
            <button type="button" role="option" aria-selected={selected} disabled={!playable && !selected} onclick={() => choose(choice)} class="menu-item">
              <span class="grid size-4 shrink-0 place-items-center"><MusicSoundscapeIcon icon={preset.icon} size={15} /></span>
              <span class="min-w-0 flex-1 truncate font-medium">{presetDisplayName(preset, t)}</span>
              {#if selected}<Check size={14} />{/if}
              {#if !playable}<span class="shrink-0 text-panel-detail text-muted-foreground">{t("music.soundscape.needsRepair")}</span>{/if}
            </button>
          {/each}
        {:else if query}
          <p class="px-3 py-6 text-center text-muted-foreground">{t("music.soundscape.choice.noMatches")}</p>
        {:else}
          <p class="px-3 py-3 text-panel-detail text-muted-foreground">{t("music.soundscape.choice.noPresets")}</p>
        {/if}
      </div>
    </div>
  </div>
{/if}
