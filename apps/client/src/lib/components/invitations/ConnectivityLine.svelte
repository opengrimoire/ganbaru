<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Wifi from "@lucide/svelte/icons/wifi";
  import type { ScopeDelivery } from "$lib/api/collaboration";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import { getSyncAuthorityState } from "$lib/stores/sync-authority.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { connectivityLine, DELIVERY_REFRESH_MS, RETRY_READ_MS, RETRY_WAIT_MS, retryOutcome } from "./connectivity";

  /**
   * Says in one sentence how a shared item's changes travel: through a server, directly with a link to the Settings
   * section that sets a server up when the owner has none, or through a server that has a problem, with a retry in
   * place.
   */
  let {
    delivery,
    isOwner,
    onRefresh,
    onBeforeOpen,
  }: {
    delivery: ScopeDelivery | undefined;
    isOwner: boolean;
    /** Reads the delivery again, after a sync pass may have changed it. */
    onRefresh: () => Promise<void>;
    /** Lets a floating surface close itself before Settings opens over it. */
    onBeforeOpen?: () => void;
  } = $props();

  const { t } = getLocalization();
  const sync = getSync();
  const syncAuthority = getSyncAuthorityState();
  const launcher = getSettingsLauncher();

  const line = $derived(connectivityLine(delivery, {
    isOwner,
    authority: syncAuthority.authority,
    paused: sync.loaded ? sync.status.paused : null,
    desktop: BUILD_PLATFORM_PROFILE.shell === "desktop",
  }));
  const statusKey = $derived(sync.loaded ? `${sync.status.state}:${sync.status.paused}:${sync.status.lastExchangeAtMs ?? "never"}:${sync.status.relay?.lastPassAtMs ?? "never"}` : null);
  let readKey: string | null = null;
  let destroyed = false;

  onMount(() => {
    const stopStatus = sync.subscribe();
    const stopAuthority = syncAuthority.subscribe();
    const reading = setInterval(() => void onRefresh(), DELIVERY_REFRESH_MS);
    return () => {
      destroyed = true;
      clearInterval(reading);
      stopStatus();
      stopAuthority();
    };
  });

  $effect(() => {
    const key = statusKey;
    const changed = key !== null && readKey !== null && key !== readKey;
    readKey = key;
    if (changed) void untrack(onRefresh);
  });

  /** Asks for a pass and waits until the delivery shows what it found; false when the failure remains. */
  async function retry(): Promise<boolean> {
    const before = delivery?.relay;
    await sync.requestSync();
    for (let waited = 0; waited < RETRY_WAIT_MS; waited += RETRY_READ_MS) {
      await new Promise((resolve) => setTimeout(resolve, RETRY_READ_MS));
      if (destroyed) return false;
      await onRefresh();
      const outcome = retryOutcome(before, delivery?.relay);
      if (outcome !== null) return outcome;
    }
    return false;
  }

  function openSettings(): void {
    onBeforeOpen?.();
    launcher.open("data");
  }
</script>

{#snippet settled(text: string, canSetUp: boolean)}
  <div class="flex items-start gap-2 text-panel-detail text-muted-foreground">
    <Wifi size={14} class="mt-0.5 shrink-0" aria-hidden="true" />
    <p class="min-w-0 flex-1" role="status">
      <span>{text}</span>
      {#if canSetUp}
        <button type="button" class="font-medium text-foreground underline-offset-2 hover:underline" onclick={openSettings}>{t("collaboration.connectivity.setUp")}</button>
      {/if}
    </p>
  </div>
{/snippet}

{#if line !== null}
  {#if line.kind === "server"}
    {@render settled(line.own ? t("collaboration.connectivity.server.own") : t("collaboration.connectivity.server.others"), false)}
  {:else if line.kind === "unknown"}
    {@render settled(t("collaboration.connectivity.unknown"), false)}
  {:else if line.kind === "paused"}
    <Notice
      tone="warning"
      role="status"
      copy={false}
      message={t("collaboration.connectivity.paused")}
      onRetry={() => sync.setPaused(false)}
      retryLabel={t("collaboration.connectivity.resume")}
    />
  {:else if line.kind === "direct"}
    {@render settled(line.canSetUp ? t("collaboration.connectivity.direct.setUp") : t("collaboration.connectivity.direct.neutral"), line.canSetUp)}
  {:else if line.kind === "stalled"}
    <Notice
      tone="warning"
      role="status"
      copy={false}
      message={t(`collaboration.connectivity.${line.problem}.${line.own ? "own" : "others"}`)}
      onRetry={retry}
      retryLabel={t("collaboration.share.retry")}
    />
  {:else}
    {#snippet review()}
      <button type="button" class="notice-action-text" onclick={openSettings}>{t("collaboration.connectivity.review")}</button>
    {/snippet}
    <Notice
      tone="warning"
      role="status"
      copy={false}
      message={t(`collaboration.connectivity.refused.${line.reason}`)}
      onRetry={retry}
      retryLabel={t("collaboration.share.retry")}
      actions={line.canReview ? review : undefined}
    />
  {/if}
{/if}
