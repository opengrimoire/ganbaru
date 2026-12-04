<script lang="ts">
  import type { Snippet } from "svelte";
  import MenuSubmenu from "$lib/components/ui/MenuSubmenu.svelte";
  import type { WorkspaceTabIcon } from "$lib/workspace-tabs/presentation";

  /** A row of a title bar menu that opens a submenu beside it; see `MenuSubmenu`. */
  let {
    label,
    icon,
    disabled = false,
    title,
    children,
  }: {
    label: string;
    icon: WorkspaceTabIcon;
    disabled?: boolean;
    /** Why the row is disabled, shown on hover. */
    title?: string;
    children: Snippet;
  } = $props();
</script>

<MenuSubmenu {label} {icon} {disabled} {title}>
  {@render children()}
</MenuSubmenu>
