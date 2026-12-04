<script lang="ts">
  import type { Snippet } from "svelte";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Save from "@lucide/svelte/icons/save";
  import X from "@lucide/svelte/icons/x";
  import CalendarScrollbar from "$lib/components/calendar/CalendarScrollbar.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  let {
    presentation,
    draftReady,
    dirty,
    saving,
    busy = false,
    error,
    title,
    discardLabel,
    closeLabel,
    saveLabel,
    note = null,
    noteFlash = 0,
    onDiscard,
    onClose,
    onSave,
    children,
    scrollElement = $bindable<HTMLElement | undefined>(),
  }: {
    presentation: "side" | "popover";
    draftReady: boolean;
    dirty: boolean;
    saving: boolean;
    busy?: boolean;
    error: string | null;
    /** Bumped to flash the note again, pointing at it when what it explains just happened. */
    noteFlash?: number;
    title: string;
    discardLabel: string;
    closeLabel: string;
    saveLabel: string;
    /** A short line beside Save about something that waits outside the settings draft, shown when no error is. */
    note?: string | null;
    onDiscard: () => void;
    onClose: () => void;
    onSave: () => void;
    children: Snippet;
    scrollElement?: HTMLElement;
  } = $props();

  const { t } = getLocalization();

  let discardConfirmOpen = $state(false);

  function confirmDiscard(): void {
    discardConfirmOpen = false;
    onDiscard();
  }
</script>

<aside
  class={cn(
    "project-settings-panel flex min-h-0 flex-col",
    presentation === "popover"
      ? "h-full w-full"
      : "w-[min(23rem,42vw)] min-w-64 shrink-0 border-l border-border bg-card max-[760px]:fixed max-[760px]:inset-2 max-[760px]:z-30 max-[760px]:w-auto max-[760px]:rounded-floating max-[760px]:border max-[760px]:shadow-floating",
  )}
>
  <header class="sticky top-0 z-10 flex shrink-0 items-center gap-2 px-3 pb-1 pt-2">
    <div class="min-w-0 flex-1">
      <div class="truncate text-[0.866667rem] font-semibold">{title}</div>
    </div>
    <button
      type="button"
      class="flex size-8 min-h-(--control-height) min-w-(--control-height) shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground disabled:cursor-not-allowed disabled:opacity-50"
      aria-label={discardLabel}
      title={discardLabel}
      disabled={!draftReady || !dirty || saving}
      onclick={() => {
        if (dirty) discardConfirmOpen = true;
      }}
    >
      <RotateCcw size={16} strokeWidth={1.75} />
    </button>
    <button
      type="button"
      class="flex size-8 min-h-(--control-height) min-w-(--control-height) shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
      aria-label={closeLabel}
      title={closeLabel}
      disabled={saving}
      onclick={onClose}
    >
      <X size={16} strokeWidth={1.75} />
    </button>
  </header>

  <form class="flex min-h-0 flex-1 flex-col" onsubmit={(event) => { event.preventDefault(); }}>
    {#if draftReady}
      <div class="relative min-h-0 flex-1">
        <div
          bind:this={scrollElement}
          data-settings-content
          use:scrollEdgeFadeAction
          class="hide-scrollbar h-full min-h-0 overflow-y-auto px-3 pb-3 pt-1"
        >
          <fieldset disabled={saving} inert={saving} class="flex min-w-0 flex-col gap-3 border-0 p-0 text-panel">
            {@render children()}
          </fieldset>
        </div>
        <CalendarScrollbar
          scrollContainer={scrollElement}
          stickyTop={8}
          stickyBottom={8}
          wheelPassthrough
        />
      </div>

      <footer class="flex shrink-0 items-center gap-2 px-3 pb-2 pt-1">
        {#if error}
          <Notice class="min-w-0 flex-1 text-panel-detail" message={error} />
        {:else if note !== null}
          <div class="flex min-w-0 flex-1 justify-end">
            {#key noteFlash}
              <p class={cn("min-w-0 truncate rounded-md px-1.5 py-0.5 text-panel-detail text-muted-foreground", noteFlash > 0 && "attention-flash")} role="status" title={note}>{note}</p>
            {/key}
          </div>
        {:else}
          <div class="min-w-0 flex-1"></div>
        {/if}
        <button
          type="button"
          class={cn(
            "flex h-8 min-h-(--control-height) shrink-0 items-center gap-1.5 rounded-md px-2 text-[0.8rem] font-medium disabled:cursor-not-allowed",
            dirty || saving ? "bg-primary text-primary-foreground hover:bg-primary/90" : "bg-secondary text-muted-foreground",
          )}
          disabled={saving || busy || !dirty}
          onclick={onSave}
        >
          <Save size={14} strokeWidth={1.75} />
          <span>{saveLabel}</span>
        </button>
      </footer>
    {/if}
  </form>
</aside>

{#if discardConfirmOpen}
  <ConfirmDialog
    title={t("calendar.view.discardUnsavedTitle")}
    message={t("calendar.view.changesLost")}
    confirmLabel={t("calendar.view.discard")}
    cancelLabel={t("common.cancel")}
    onConfirm={confirmDiscard}
    onCancel={() => {
      discardConfirmOpen = false;
    }}
  />
{/if}

<style>
  .project-settings-panel {
    --cal-scrollbar-thumb: color-mix(in srgb, var(--card-foreground) 18%, var(--card));
    --cal-scrollbar-thumb-hover: color-mix(in srgb, var(--card-foreground) 36%, var(--card));
  }
</style>
