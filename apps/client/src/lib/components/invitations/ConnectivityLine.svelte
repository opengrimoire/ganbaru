<script lang="ts">
  import { onMount, untrack, type Snippet } from "svelte";
  import type { ScopeDelivery } from "$lib/api/collaboration";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationServer } from "$lib/stores/invitation-server.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { deliveryOffHost } from "./mailbox-setup";
  import { connectivityLine, connectivityRetries, DELIVERY_REFRESH_MS, RETRY_READ_MS, RETRY_WAIT_MS, retryOutcome } from "./connectivity";

  /**
   * Warns in one short line when a shared item's delivery needs the viewer: a server to set up, a paused sync, or a
   * server with a problem, with a retry where another pass can help or a Settings link in place. Delivery that works
   * shows `fallback` instead, so a footer line shares its place with the problem, which comes first.
   */
  let {
    delivery,
    isOwner,
    onRefresh,
    onBeforeOpen,
    fallback,
    class: className,
  }: {
    /** How the item's changes travel; undefined for an item that is not shared. */
    delivery: ScopeDelivery | undefined;
    isOwner: boolean;
    /** Reads the delivery again, after a sync pass may have changed it. */
    onRefresh: () => Promise<void>;
    /** Lets a floating surface close itself before Settings opens over it. */
    onBeforeOpen?: () => void;
    /** Shown while delivery needs nothing from the viewer. */
    fallback?: Snippet;
    class?: string;
  } = $props();

  const { t } = getLocalization();
  const sync = getSync();
  const launcher = getSettingsLauncher();

  const line = $derived(connectivityLine(delivery, {
    isOwner,
    paused: sync.loaded ? sync.status.paused : null,
    desktop: BUILD_PLATFORM_PROFILE.shell === "desktop",
  }));
  const statusKey = $derived(sync.loaded ? `${sync.status.state}:${sync.status.paused}:${sync.status.lastExchangeAtMs ?? "never"}:${sync.status.relay?.lastPassAtMs ?? "never"}` : null);
  let readKey: string | null = null;
  let destroyed = false;

  onMount(() => {
    const stopStatus = sync.subscribe();
    // An item that is not shared has no delivery to read again.
    const reading = setInterval(() => {
      if (delivery !== undefined) void onRefresh();
    }, DELIVERY_REFRESH_MS);
    return () => {
      destroyed = true;
      clearInterval(reading);
      stopStatus();
    };
  });

  $effect(() => {
    const key = statusKey;
    const changed = key !== null && readKey !== null && key !== readKey;
    readKey = key;
    if (changed && untrack(() => delivery) !== undefined) void untrack(onRefresh);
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

  /** Turns on the delivery of the vault's full copy in place, or opens Settings, where a vault gets its server. */
  async function setUpServer(): Promise<void> {
    const server = getInvitationServer();
    await server.refresh();
    if (destroyed) return;
    if (deliveryOffHost(server.setup) === null) openSettings();
    else server.openDialog();
  }
</script>

{#snippet review()}
  <button type="button" class="notice-action-text" onclick={openSettings}>{t("collaboration.connectivity.review")}</button>
{/snippet}

{#snippet setUp()}
  <button type="button" class="notice-action-text" onclick={() => void setUpServer()}>{t("collaboration.connectivity.setUp")}</button>
{/snippet}

{#if line === null}
  {@render fallback?.()}
{:else if line.kind === "paused"}
  <Notice
    class={className}
    tone="warning"
    role="status"
    copy={false}
    message={t("collaboration.connectivity.paused")}
    onRetry={() => sync.setPaused(false)}
    retryLabel={t("collaboration.connectivity.resume")}
  />
{:else if line.kind === "setUp"}
  <Notice class={className} tone="warning" role="status" copy={false} message={t("collaboration.connectivity.noServer")} actions={setUp} />
{:else}
  <Notice
    class={className}
    tone="warning"
    role="status"
    copy={false}
    message={line.kind === "stalled"
      ? t(`collaboration.connectivity.${line.problem}.${line.own ? "own" : "others"}`)
      : t(`collaboration.connectivity.refused.${line.reason}`)}
    onRetry={connectivityRetries(line) ? retry : undefined}
    retryLabel={t("collaboration.share.retry")}
    actions={line.kind === "refused" && line.canReview ? review : undefined}
  />
{/if}
