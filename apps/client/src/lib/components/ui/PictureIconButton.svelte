<script lang="ts">
  import Shapes from "@lucide/svelte/icons/shapes";
  import type IconPicker from "$lib/components/icon-picker/IconPicker.svelte";
  import ProjectIcon from "$lib/components/projects/ProjectIcon.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { pictureIconFromPickerValue, pictureIconPickerValue } from "$lib/profile/picture-icon";
  import { cn } from "$lib/utils";

  /**
   * Chooses the icon of a picture from the Lucide icons. The picker loads on first use, and it stays inside the panel or
   * sheet that hosts the button, so choosing an icon does not dismiss it.
   */
  let {
    icon,
    class: className = "",
    onChange,
    onOpenChange,
  }: {
    /** Slug of the chosen icon, or null before one is chosen. */
    icon: string | null;
    /** Styles the button. */
    class?: string;
    onChange: (icon: string) => void;
    onOpenChange?: (open: boolean) => void;
  } = $props();

  type PickerLoad = { phase: "idle" } | { phase: "loading" } | { phase: "failed" } | { phase: "ready"; Picker: typeof IconPicker };

  const { t } = getLocalization();
  let load = $state.raw<PickerLoad>({ phase: "idle" });
  let element = $state<HTMLButtonElement | null>(null);

  /** Opens the picker, as pressing the button does. */
  export function open(): void {
    element?.click();
  }

  /** Loads the picker on first use; it then opens itself through `initiallyOpen`. */
  async function loadPicker(): Promise<void> {
    if (load.phase === "loading" || load.phase === "ready") return;
    load = { phase: "loading" };
    try {
      load = { phase: "ready", Picker: (await import("$lib/components/icon-picker/IconPicker.svelte")).default };
    } catch (error: unknown) {
      console.error("Failed to load the icon picker", error);
      load = { phase: "failed" };
    }
  }

  function choose(value: string): void {
    const chosen = pictureIconFromPickerValue(value);
    if (chosen !== null) onChange(chosen);
  }
</script>

{#snippet button(expanded: boolean, toggle: () => void, panelId: string)}
  <button
    bind:this={element}
    type="button"
    class={cn("min-w-0", className)}
    aria-haspopup="dialog"
    aria-expanded={expanded}
    aria-controls={expanded ? panelId : undefined}
    aria-busy={load.phase === "loading" || undefined}
    onclick={toggle}
  >
    {#if icon === null}
      <Shapes size={16} strokeWidth={1.75} class="shrink-0" aria-hidden="true" />
    {:else}
      <ProjectIcon name={pictureIconPickerValue(icon)} size={16} strokeWidth={1.75} class="shrink-0" />
    {/if}
    <span class="min-w-0 truncate">{t(icon === null ? "settings.profileIdentity.chooseIcon" : "settings.profileIdentity.changeIcon")}</span>
  </button>
{/snippet}

{#if load.phase === "ready"}
  {@const Picker = load.Picker}
  <Picker
    value={pictureIconPickerValue(icon)}
    onChange={choose}
    ariaLabel={t("settings.profileIdentity.chooseIcon")}
    showEmoji={false}
    showUpload={false}
    showRemove={false}
    showCustomEmoji={false}
    showIconColor={false}
    nested
    panelAlign="start"
    initiallyOpen
    {onOpenChange}
  >
    {#snippet trigger({ open: expanded, toggle, panelId })}{@render button(expanded, toggle, panelId)}{/snippet}
  </Picker>
{:else}
  {@render button(false, () => void loadPicker(), "")}
  {#if load.phase === "failed"}
    <Notice message={t("settings.profileIdentity.iconsFailed")} onRetry={() => void loadPicker()} />
  {/if}
{/if}
