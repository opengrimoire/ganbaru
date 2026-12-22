<script lang="ts">
  import type { PairingQrMatrix } from "$lib/api/sync-devices";

  /** The QR code of a contact code, dark on white in every theme so any camera reads it. */
  let { matrix, label, hidden = false, class: className = "" }: {
    matrix: PairingQrMatrix;
    label: string;
    /** The code is only a placeholder, so assistive technology skips it. */
    hidden?: boolean;
    class?: string;
  } = $props();

  const QUIET_ZONE_MODULES = 2;
  const side = $derived(matrix.width + 2 * QUIET_ZONE_MODULES);
</script>

<svg
  viewBox={`${-QUIET_ZONE_MODULES} ${-QUIET_ZONE_MODULES} ${side} ${side}`}
  class={["aspect-square bg-white", className]}
  role="img"
  aria-label={label}
  aria-hidden={hidden}
  shape-rendering="crispEdges"
>
  <rect x={-QUIET_ZONE_MODULES} y={-QUIET_ZONE_MODULES} width={side} height={side} fill="white" />
  {#each matrix.modules as enabled, index (index)}
    {#if enabled}
      <rect x={index % matrix.width} y={Math.floor(index / matrix.width)} width="1" height="1" fill="black" />
    {/if}
  {/each}
</svg>
