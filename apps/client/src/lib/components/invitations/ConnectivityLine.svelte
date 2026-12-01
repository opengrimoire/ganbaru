<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Wifi from "@lucide/svelte/icons/wifi";
  import type { ScopeDelivery } from "$lib/api/collaboration";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import { getSyncAuthorityState } from "$lib/stores/sync-authority.svelte";
  import { connectivityLine } from "./connectivity";

  /**
   * Says in one sentence how a shared item's changes travel: through a server, only directly with a link to the
   * Settings section that sets a server up, or through a server that has a problem, with a retry in place.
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

  const line = $derived(connectivityLine(delivery, isOwner, syncAuthority.authority));
  const statusKey = $derived(sync.loaded ? `${sync.status.state}:${sync.status.relay?.lastPassAtMs ?? "never"}` : null);
  let readKey: string | null = null;

  onMount(() => {
    const stopStatus = sync.subscribe();
    const stopAuthority = syncAuthority.subscribe();
    return () => {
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

  async function retry(): Promise<void> {
    await sync.requestSync();
    await onRefresh();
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
  {:else if line.kind === "direct"}
    {@render settled(line.canSetUp ? t("collaboration.connectivity.direct.own") : t("collaboration.connectivity.direct.others"), line.canSetUp)}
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
    <Notice tone="warning" role="status" copy={false} message={t(`collaboration.connectivity.refused.${line.reason}`)} onRetry={retry} retryLabel={t("collaboration.share.retry")}>
      {#snippet actions()}
        <button type="button" class="notice-action-text" onclick={openSettings}>{t("collaboration.connectivity.review")}</button>
      {/snippet}
    </Notice>
  {/if}
{/if}
