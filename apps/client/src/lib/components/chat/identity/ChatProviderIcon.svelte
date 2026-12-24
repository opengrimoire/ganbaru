<script lang="ts">
  import { providerIcon } from "$lib/chat/provider-icons";

  let {
    familyId,
    label,
    monochromeColor = null,
    colorOverride = null,
    monochrome = false,
    size = 15,
  }: {
    familyId: string;
    label: string;
    monochromeColor?: string | null;
    colorOverride?: string | null;
    monochrome?: boolean;
    size?: number;
  } = $props();

  const icon = $derived(providerIcon(familyId));
  const initials = $derived(label.trim().split(/\s+/u).slice(0, 2).map((word) => word[0]?.toUpperCase() ?? "").join(""));
</script>

<span
  class="provider-icon"
  style:width={`${size}px`}
  style:height={`${size}px`}
  style:--provider-monochrome={monochromeColor ?? "var(--foreground)"}
  style:color={colorOverride ?? (monochrome ? undefined : icon?.color)}
  aria-hidden="true"
>
  {#if icon}
    <svg viewBox={icon.viewBox} role="presentation">
      {#each icon.paths as path (path.d)}
        <path d={path.d} opacity={path.opacity} fill-rule={path.fillRule} />
      {/each}
    </svg>
  {:else}
    <span class="provider-initials">{initials || "AI"}</span>
  {/if}
</span>

<style>
  .provider-icon { display: inline-grid; flex: 0 0 auto; place-items: center; color: var(--provider-monochrome); }
  .provider-icon svg { display: block; width: 100%; height: 100%; fill: currentColor; }
  .provider-initials { color: currentColor; font-size: 0.6em; font-weight: 700; line-height: 1; }
</style>
