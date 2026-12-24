<script lang="ts">
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import { floatPanel } from "$lib/components/contacts/float-panel";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { focusFirstMenuItem, moveMenuFocus } from "$lib/utils/menu-keyboard";

  /** The less common actions of one person or shared item, behind the row's ellipsis button. */
  interface RowMenuItem {
    label: string;
    destructive?: boolean;
    onSelect: () => void;
  }

  let { name, items, disabled = false }: {
    /** The person or item the actions are for. */
    name: string;
    items: readonly RowMenuItem[];
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();
  let open = $state(false);
  let button = $state<HTMLButtonElement | null>(null);
  let menu = $state<HTMLDivElement | null>(null);

  $effect(() => {
    if (menu !== null) focusFirstMenuItem(menu);
  });

  function moveFocus(event: KeyboardEvent): void {
    if (menu !== null && moveMenuFocus(menu, event.key)) event.preventDefault();
  }

  function select(item: RowMenuItem): void {
    open = false;
    item.onSelect();
  }
</script>

<button
  bind:this={button}
  type="button"
  class="row-menu-trigger"
  aria-label={t("contacts.list.actions", name)}
  aria-haspopup="menu"
  aria-expanded={open}
  {disabled}
  onclick={() => { open = !open; }}
><Ellipsis size={16} aria-hidden="true" /></button>
{#if open && button !== null}
  <div
    bind:this={menu}
    use:floatPanel={{ anchor: button, width: FLOATING_WIDTH.sm, horizontalAlign: "end", onDismiss: () => { open = false; }, onKeydown: moveFocus }}
    class="surface-floating fixed z-90 flex flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={t("contacts.list.actions", name)}
    data-app-floating-surface
  >
    <div class="surface-floating-body flex min-h-0 flex-col overflow-y-auto">
      {#each items as item (item.label)}
        <button type="button" role="menuitem" class={["menu-item", item.destructive && "menu-item-destructive"]} onclick={() => select(item)}>{item.label}</button>
      {/each}
    </div>
  </div>
{/if}

<style>
  .row-menu-trigger { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--floating-item-radius); color: var(--muted-foreground); }
  .row-menu-trigger:hover:not(:disabled), .row-menu-trigger[aria-expanded="true"] { background: var(--accent); color: var(--foreground); }
  .row-menu-trigger:disabled { opacity: 0.4; }
  @media (pointer: coarse) { .row-menu-trigger { width: 2.5rem; height: 2.5rem; } }
</style>
