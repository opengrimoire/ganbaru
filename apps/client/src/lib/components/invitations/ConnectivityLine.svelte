<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { ScopeDelivery } from "$lib/api/collaboration";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import { getSyncAuthorityState } from "$lib/stores/sync-authority.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { connectivityLine, DELIVERY_REFRESH_MS, RETRY_READ_MS, RETRY_WAIT_MS, retryOutcome } from "./connectivity";

  /**
   * Warns when a shared item's delivery needs the viewer: a server to set up, a paused sync, or a server with a
   * problem, with a retry or a Settings link in place. Delivery that works shows nothing.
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

{#snippet review()}
  <button type="button" class="notice-action-text" onclick={openSettings}>{t("collaboration.connectivity.review")}</button>
{/snippet}

{#snippet setUp()}
  <button type="button" class="notice-action-text" onclick={openSettings}>{t("collaboration.connectivity.setUp")}</button>
{/snippet}

{#if line !== null}
  {#if line.kind === "paused"}
    <Notice
      tone="warning"
      role="status"
      copy={false}
      message={t("collaboration.connectivity.paused")}
      onRetry={() => sync.setPaused(false)}
      retryLabel={t("collaboration.connectivity.resume")}
    />
  {:else if line.kind === "setUp"}
    <Notice tone="warning" role="status" copy={false} message={t("collaboration.connectivity.noServer")} actions={setUp} />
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
