<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import Trash2 from "@lucide/svelte/icons/trash";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalKeyboardLayer } from "$lib/modal-focus";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { focusFirstMenuItem, moveMenuFocus } from "$lib/utils/menu-keyboard";
  import { portal } from "$lib/utils/portal";
  import type { OwnProjectRow, OwnProjectsEditor } from "$lib/vault/own-projects-editor.svelte";

  /** The menu of one project on the welcome projects screen: which group it goes in, and taking it off the list. */
  let { editor, row, class: className = "" }: { editor: OwnProjectsEditor; row: OwnProjectRow; class?: string } = $props();

  const { t } = getLocalization();
  let open = $state(false);
  let button = $state<HTMLButtonElement>();
  let menu = $state<HTMLDivElement | null>(null);
  const label = $derived(t("vaultSetup.ownProjects.projectActions", row.name.trim()));

  $effect(() => {
    const element = menu;
    if (element === null) return;
    focusFirstMenuItem(element);
    return activateModalKeyboardLayer((event) => {
      if (event.key === "Escape" || event.key === "Tab") {
        event.preventDefault();
        open = false;
        button?.focus({ preventScroll: true });
      } else if (moveMenuFocus(element, event.key)) {
        event.preventDefault();
      }
    });
  });

  function run(action: () => void): void {
    open = false;
    action();
  }
</script>

<button
  bind:this={button}
  type="button"
  class={className}
  aria-label={label}
  aria-haspopup="menu"
  aria-expanded={open}
  onclick={() => (open = !open)}
>
  <Ellipsis size={18} strokeWidth={1.75} aria-hidden="true" />
</button>

{#if open}
  <div
    bind:this={menu}
    use:portal={button?.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    use:anchoredPopover={{ anchor: button, horizontalAlign: "end", onOutside: () => (open = false) }}
    class="surface-floating fixed z-80 flex w-floating-sm flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={label}
    data-app-floating-surface
  >
    <div class="surface-floating-body flex min-h-0 flex-col overflow-y-auto">
      {#if editor.groups.length > 0}
        <button type="button" role="menuitem" class="menu-item" onclick={() => run(() => editor.moveProject(row.key, null))}>
          <span class="min-w-0 flex-1 truncate text-left">{t("projects.navigator.noGroup")}</span>
          {#if row.groupKey === null}<Check aria-hidden="true" />{/if}
        </button>
        {#each editor.groups as group (group.key)}
          {#if group.name.trim() || group.key === row.groupKey}
            <button type="button" role="menuitem" class="menu-item" onclick={() => run(() => editor.moveProject(row.key, group.key))}>
              <ProjectAvatar place={group} size={16} />
              <span class="min-w-0 flex-1 truncate text-left">{group.name.trim() || t("projects.navigator.groupName")}</span>
              {#if row.groupKey === group.key}<Check aria-hidden="true" />{/if}
            </button>
          {/if}
        {/each}
      {/if}
      <button type="button" role="menuitem" class="menu-item" onclick={() => run(() => editor.addGroup(row.key))}>
        <FolderPlus aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate text-left">{t("vaultSetup.ownProjects.newGroup")}</span>
      </button>
      {#if editor.canRemoveProject(row)}
        <button type="button" role="menuitem" class="menu-item" onclick={() => run(() => editor.removeProject(row.key))}>
          <Trash2 aria-hidden="true" />
          <span class="min-w-0 flex-1 truncate text-left">{t("vaultSetup.ownProjects.remove")}</span>
        </button>
      {/if}
    </div>
  </div>
{/if}
