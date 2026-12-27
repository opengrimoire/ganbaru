<script lang="ts">
  import { tick } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import { PROJECT_VIEW_TYPE_ICONS, projectViewTypeLabel } from "$lib/components/projects/sidebar/project-view-presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ProjectViewType } from "$lib/projects/types";
  import type { ProjectViewAddOption } from "$lib/projects/views";
  import { cn } from "$lib/utils";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  /** The icon button before a new view's name, which shows the view's type and opens the menu that changes it. */
  let {
    value,
    options,
    class: className = undefined,
    iconSize = 16,
    iconStrokeWidth = 1.6,
    disabled = false,
    portalled = false,
    onSelect,
  }: {
    value: ProjectViewType;
    options: readonly ProjectViewAddOption[];
    class?: string;
    iconSize?: number;
    iconStrokeWidth?: number;
    disabled?: boolean;
    /** Moves the menu to the page body, for hosts that would clip it or cover it. */
    portalled?: boolean;
    onSelect: (viewType: ProjectViewType) => void;
  } = $props();

  const { t } = getLocalization();

  let open = $state(false);
  let button = $state<HTMLButtonElement | null>(null);
  let menu = $state<HTMLDivElement | null>(null);

  const Icon = $derived(PROJECT_VIEW_TYPE_ICONS[value]);
  const label = $derived(t("projects.sidebar.viewType", projectViewTypeLabel(t, value)));

  function attachToBody(node: HTMLElement): () => void {
    return portal(node).destroy;
  }

  function menuItems(): HTMLElement[] {
    return [...(menu?.querySelectorAll<HTMLElement>("[role='menuitem']:not([aria-disabled])") ?? [])];
  }

  function toggle(): void {
    open = !open;
    if (open) void tick().then(() => menuItems()[0]?.focus());
  }

  function choose(option: ProjectViewAddOption): void {
    if (!option.available) return;
    open = false;
    onSelect(option.viewType);
  }

  function handleMenuKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape" || event.key === "ArrowLeft") {
      event.preventDefault();
      event.stopPropagation();
      open = false;
      button?.focus();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const items = menuItems();
    if (items.length === 0) return;
    const current = items.findIndex((item) => item === document.activeElement);
    items[(current + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
  }
</script>

<button
  bind:this={button}
  type="button"
  class={cn("flex shrink-0 items-center justify-center hover:bg-accent aria-expanded:bg-accent", className)}
  aria-label={label}
  title={label}
  aria-haspopup="menu"
  aria-expanded={open}
  {disabled}
  data-project-view-type-button
  onclick={toggle}
>
  <Icon size={iconSize} strokeWidth={iconStrokeWidth} />
</button>

{#if open}
  <div
    bind:this={menu}
    {@attach portalled && attachToBody}
    use:anchoredPopover={{ anchor: button ?? undefined, onOutside: () => { open = false; } }}
    class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={label}
    data-app-floating-surface
    data-project-view-type-menu
    onkeydown={handleMenuKeydown}
  >
    <div class="surface-floating-body flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden" use:scrollEdgeFadeAction>
      {#each options as option (option.viewType)}
        {@const OptionIcon = PROJECT_VIEW_TYPE_ICONS[option.viewType]}
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          aria-disabled={option.available ? undefined : "true"}
          data-app-tooltip={option.available ? undefined : t("projects.sidebar.viewAlreadyAdded")}
          data-project-add-view={option.viewType}
          onclick={() => choose(option)}
        >
          <OptionIcon />
          <span class="min-w-0 flex-1 truncate">{projectViewTypeLabel(t, option.viewType)}</span>
          {#if option.viewType === value}<Check class="size-3.5 shrink-0" aria-hidden="true" />{/if}
        </button>
      {/each}
    </div>
  </div>
{/if}
