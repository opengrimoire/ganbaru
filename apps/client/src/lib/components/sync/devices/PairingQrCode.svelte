<script lang="ts">
  import { onMount } from "svelte";
  import type { PairingInvitation } from "$lib/api/sync-devices";
  import MaskedCodeCopy from "$lib/components/ui/MaskedCodeCopy.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatPairingCountdown } from "$lib/sync/add-device-onboarding";

  /**
   * A pairing invitation as its QR code or as its text code to copy, with the time left before it
   * refreshes. Both views share the countdown, so the invitation refreshes whichever one shows.
   */
  let {
    invitation,
    view = "qr",
    onExpired,
  }: {
    invitation: PairingInvitation;
    /** Whether the QR code or the text code shows. */
    view?: "qr" | "code";
    onExpired?: () => void;
  } = $props();

  const { t } = getLocalization();
  const quietZoneModules = 4;
  let now = $state(Date.now());
  let refreshRequestedFor = $state<string | null>(null);
  const remaining = $derived(Math.max(0, invitation.expiresAtMs - now));

  $effect(() => {
    if (remaining > 0 || refreshRequestedFor === invitation.invitation) return;
    refreshRequestedFor = invitation.invitation;
    onExpired?.();
  });

  onMount(() => {
    const timer = window.setInterval(() => { now = Date.now(); }, 250);
    return () => window.clearInterval(timer);
  });
</script>

<div class="grid justify-items-center gap-3">
  {#if view === "code"}
    <MaskedCodeCopy text={invitation.invitation} />
  {:else}
    <svg
      viewBox={`${-quietZoneModules} ${-quietZoneModules} ${invitation.qr.width + quietZoneModules * 2} ${invitation.qr.width + quietZoneModules * 2}`}
      class="aspect-square w-full bg-white"
      role="img"
      aria-label={t("syncDevices.qrAlt")}
      shape-rendering="crispEdges"
    >
      <rect
        x={-quietZoneModules}
        y={-quietZoneModules}
        width={invitation.qr.width + quietZoneModules * 2}
        height={invitation.qr.width + quietZoneModules * 2}
        fill="white"
      />
      {#each invitation.qr.modules as enabled, index}
        {#if enabled}
          <rect
            x={index % invitation.qr.width}
            y={Math.floor(index / invitation.qr.width)}
            width="1"
            height="1"
            fill="black"
          />
        {/if}
      {/each}
    </svg>
  {/if}
  <p class="h-5 text-center text-[0.8rem] tabular-nums text-muted-foreground" aria-live="polite">
    {remaining > 0
      ? t("syncDevices.refreshesIn", formatPairingCountdown(remaining))
      : t("syncDevices.refreshingCode")}
  </p>
</div>
