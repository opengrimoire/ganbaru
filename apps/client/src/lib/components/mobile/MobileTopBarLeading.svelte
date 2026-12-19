<script lang="ts">
  import { getMobileTopBarLeading } from "$lib/stores/mobile-top-bar.svelte";

  /** Draws the control the open workspace view supplies for the start of the phone's top bar, if any. */
  const leading = getMobileTopBarLeading();
</script>

{#if leading.current}{@render leading.current()}{/if}
