<!--
  @component
  The gear of the Calendar header. Its panel loads on the first open, so the project settings dialog and the panel's
  shell stay out of startup; a failed load shows its notice with a retry where the panel would be. It owns the calendar
  import, so an import that outlives the panel still reports how it ended.
-->
<script lang="ts">
  import { onDestroy } from "svelte";
  import Settings from "@lucide/svelte/icons/settings";
  import { createCalendarImport } from "$lib/components/settings/sections/calendar-import.svelte";
  import ActionToast from "$lib/components/ui/ActionToast.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import PickerDialog from "$lib/components/ui/PickerDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";

  type CalendarOptionsPanelComponent = typeof import("./CalendarOptionsPanel.svelte").default;

  let {
    projectId = null,
    mobileLayout = false,
    onOpen,
  }: {
    /** The project this Calendar is scoped to, or null for the main Calendar. */
    projectId?: string | null;
    mobileLayout?: boolean;
    /** Runs when the panel opens, so the header can close its other pickers. */
    onOpen: () => void;
  } = $props();

  type OptionsState =
    | { phase: "closed" }
    | { phase: "loading" }
    | { phase: "failed" }
    | { phase: "open"; Panel: CalendarOptionsPanelComponent };

  const TOAST_TIMEOUT_MS = 5_000;

  const { t } = getLocalization();
  const projects = useProjects();

  let options = $state.raw<OptionsState>({ phase: "closed" });
  let button = $state<HTMLButtonElement | null>(null);
  let toast = $state<string | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  const calendarImport = createCalendarImport(showToast);
  const isOpen = $derived(options.phase !== "closed");

  onDestroy(() => clearTimeout(toastTimer));

  function showToast(message: string): void {
    clearTimeout(toastTimer);
    toast = message;
    toastTimer = setTimeout(dismissToast, TOAST_TIMEOUT_MS);
  }

  function dismissToast(): void {
    clearTimeout(toastTimer);
    toast = null;
  }

  function toggle(): void {
    if (options.phase !== "closed") {
      close();
      return;
    }
    onOpen();
    calendarImport.clearWarnings();
    void projects.ensureLoaded().catch((error: unknown) => {
      console.error("load projects for the calendar options failed", error);
    });
    void loadPanel();
  }

  /** Loads the panel and opens it, unless the options closed or a newer load started meanwhile. */
  async function loadPanel(): Promise<void> {
    const loading: OptionsState = { phase: "loading" };
    options = loading;
    try {
      const module = await import("./CalendarOptionsPanel.svelte");
      if (options === loading) options = { phase: "open", Panel: module.default };
    } catch (error: unknown) {
      console.error("load the calendar options panel failed", error);
      if (options === loading) options = { phase: "failed" };
    }
  }

  function close(): void {
    options = { phase: "closed" };
  }
</script>

{#snippet failure()}
  <Notice
    message={t("common.viewLoadFailed", t("calendar.toolbar.options"))}
    onRetry={loadPanel}
    copy={false}
    onDismiss={close}
  />
{/snippet}

<div data-calendar-mobile-fixed={mobileLayout || undefined} class="relative shrink-0 {mobileLayout ? '' : 'ml-1'}">
  <button
    bind:this={button}
    type="button"
    onclick={toggle}
    class="flex items-center justify-center text-foreground transition-colors hover:bg-accent {isOpen ? 'bg-accent' : ''} {mobileLayout ? 'mobile-chrome-button w-(--mobile-chrome-column)' : 'h-7 w-7 rounded-md'}"
    title={t("calendar.toolbar.options")}
    aria-label={t("calendar.toolbar.options")}
    aria-haspopup="dialog"
    aria-expanded={isOpen}
  >
    <Settings size={14} strokeWidth={1.75} />
  </button>
</div>

{#if options.phase === "open"}
  {@const Panel = options.Panel}
  <Panel {projectId} {mobileLayout} anchor={button} {calendarImport} onClose={close} />
{:else if options.phase === "failed" && mobileLayout}
  <PickerDialog label={t("calendar.toolbar.options")} onClose={close}>{@render failure()}</PickerDialog>
{:else if options.phase === "failed" && button}
  <div
    use:portal
    use:anchoredPopover={{ anchor: button, horizontalAlign: "end", onOutside: close }}
    class="surface-floating surface-floating-body fixed z-90 w-floating"
    role="dialog"
    aria-label={t("calendar.toolbar.options")}
  >
    {@render failure()}
  </div>
{/if}

{#if toast !== null}
  <div use:portal class="contents">
    <ActionToast message={toast} class="z-95" onDismiss={dismissToast} />
  </div>
{/if}
