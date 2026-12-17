<!--
  @component
  The phone form of a row or context menu: a bottom sheet titled with the item it acts on, holding `menu-item` rows.
  The backdrop, Back, and Escape close it; an inline step such as a destination list expands inside it.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import BottomSheet from "./BottomSheet.svelte";

  let {
    title,
    onClose,
    children,
    class: className = "",
  }: {
    /** Name of the item the actions apply to, shown above them and used as the accessible name. */
    title: string;
    onClose: () => void;
    children: Snippet;
    /** Extra classes for the menu body, such as a hook other styles target. */
    class?: string;
  } = $props();
</script>

<BottomSheet label={title} {onClose}>
  <div class="flex min-h-0 flex-col">
    <h2 class="truncate px-4 pb-1 pt-1 font-semibold">{title}</h2>
    <div class={`surface-floating-body flex min-h-0 flex-col overflow-y-auto overscroll-contain ${className}`} role="menu" aria-label={title}>
      {@render children()}
    </div>
  </div>
</BottomSheet>
