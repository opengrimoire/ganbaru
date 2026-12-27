<script lang="ts">
  import { onMount } from "svelte";
  import BrowserExtensionSteps from "./BrowserExtensionSteps.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { appSessionStartedAt } from "$lib/stores/app-session";
  import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";

  /** Shows only while the browser extension is not connected, or when Ganbaru cannot tell. */

  const EXTENSION_STARTUP_GRACE_MS = 45_000;
  const EXTENSION_STARTUP_PENDING_REASONS = new Set([
    "connection is from an older app session",
    "no extension connection has been recorded",
  ]);
  const NOTICE_CLASS = "px-1 text-[0.8rem] leading-5";

  const extensionConnection = getDistractionsExtensionConnection();
  const { t } = getLocalization();

  /** Whether the person asked for the install steps, which leave once the extension connects. */
  let stepsOpen = $state(false);

  const extensionStatus = $derived(extensionConnection.status);
  const extensionStatusError = $derived(extensionConnection.error);
  /** The extension reports every 30 seconds, so a silent one is not a problem yet right after the app starts. */
  const extensionStatusWaitingForFirstConnection = $derived.by(() => {
    if (!extensionStatus || extensionStatus.connected) return false;
    if (!extensionStatus.reason || !EXTENSION_STARTUP_PENDING_REASONS.has(extensionStatus.reason)) {
      return false;
    }
    const sessionStartedAtMs = Date.parse(appSessionStartedAt);
    const checkedAtMs = Date.parse(extensionStatus.checkedAt);
    if (!Number.isFinite(sessionStartedAtMs) || !Number.isFinite(checkedAtMs)) return false;
    return checkedAtMs - sessionStartedAtMs <= EXTENSION_STARTUP_GRACE_MS;
  });

  /** Retries a failed status read and reports whether the extension status is readable again. */
  async function retryExtensionStatus(): Promise<boolean> {
    await extensionConnection.refresh();
    return extensionConnection.error === null;
  }

  onMount(() => {
    const stop = extensionConnection.start();
    const resume = () => extensionConnection.resume();
    const resumeWhenVisible = () => {
      if (document.visibilityState === "visible") resume();
    };
    window.addEventListener("focus", resume);
    document.addEventListener("visibilitychange", resumeWhenVisible);
    return () => {
      window.removeEventListener("focus", resume);
      document.removeEventListener("visibilitychange", resumeWhenVisible);
      stop();
    };
  });
</script>

{#if !extensionStatus && extensionStatusError}
  <Notice
    class={NOTICE_CLASS}
    message={t("settings.distractions.extension.unavailable")}
    copy={`${t("settings.distractions.extension.unavailable")}: ${extensionStatusError}`}
    onRetry={retryExtensionStatus}
  />
{:else if extensionStatus && !extensionStatus.connected && !extensionStatusWaitingForFirstConnection}
  <Notice
    class={NOTICE_CLASS}
    tone="warning"
    role="status"
    copy={false}
    message={t("settings.distractions.extension.notConnected")}
  >
    {#snippet actions()}
      {#if !stepsOpen}
        <button type="button" class="notice-action-text" onclick={() => (stepsOpen = true)}>
          {t("settings.distractions.extension.install")}
        </button>
      {/if}
    {/snippet}
  </Notice>
  {#if stepsOpen}
    <div class="px-1 pt-3"><BrowserExtensionSteps /></div>
  {/if}
{/if}
