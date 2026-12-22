<script lang="ts">
  import Eye from "@lucide/svelte/icons/eye";
  import { onMount } from "svelte";
  import FocusAccessGuideDialog from "$lib/components/mobile/focus-access/FocusAccessGuideDialog.svelte";
  import { SETTINGS_PRIMARY_BUTTON_CLASS, SETTINGS_SECONDARY_ICON_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { focusAccessBody, focusAccessDisclosure } from "$lib/mobile/focus-access-copy";
  import {
    mobileDistractionsAccessStatus,
    openMobileDistractionsAccessibilitySettings,
    openMobileDistractionsUsageAccessSettings,
    type MobileDistractionsAccessStatus,
  } from "$lib/scheduling/mobile-distractions";
  import {
    failAsyncRequest,
    idleAsyncResource,
    resolveAsyncRequest,
    startAsyncRequest,
    type AsyncResource,
  } from "$lib/utils/async-resource";

  /**
   * The Android permissions app blocking and limits still need, and nothing once both are on. Each row is the
   * disclosure for its access, with the onboarding's wording, right beside the button that opens the system settings.
   */
  type AccessStep = "usage-access" | "app-blocking";

  const { t } = getLocalization();
  /** Android access status; focus and visibility both refresh it on return, so only the newest read settles. */
  let statusResource = $state.raw<AsyncResource<MobileDistractionsAccessStatus | null>>(idleAsyncResource(null));
  let openFailed = $state(false);
  let guideStep = $state<AccessStep | null>(null);

  const appLabel = $derived(t("common.appName"));
  const statusFailed = $derived(statusResource.status === "failed");
  const missing = $derived.by((): AccessStep[] => {
    const status = statusResource.data;
    if (!status) return [];
    const steps: AccessStep[] = [];
    if (!status.usageAccess) steps.push("usage-access");
    if (!status.accessibility) steps.push("app-blocking");
    return steps;
  });
  /** The guide closes by itself once its permission is on. */
  const shownGuide = $derived(guideStep !== null && missing.includes(guideStep) ? guideStep : null);

  async function refreshStatus(): Promise<void> {
    openFailed = false;
    const started = startAsyncRequest(statusResource);
    statusResource = started.resource;
    try {
      const next = await mobileDistractionsAccessStatus();
      statusResource = resolveAsyncRequest(statusResource, started.token, next);
    } catch (error) {
      console.warn("Android Distractions access status failed", error);
      statusResource = failAsyncRequest(statusResource, started.token, "unavailable");
    }
  }

  /** Reads the status again for the error notice, and rejects when it still cannot be read. */
  async function retryStatus(): Promise<void> {
    await refreshStatus();
    if (statusFailed) throw new Error("Android Distractions access status is unavailable");
  }

  async function openSettings(step: AccessStep): Promise<void> {
    guideStep = null;
    openFailed = false;
    try {
      if (step === "usage-access") await openMobileDistractionsUsageAccessSettings();
      else await openMobileDistractionsAccessibilitySettings();
    } catch (error) {
      console.warn("Android Distractions settings failed", error);
      openFailed = true;
    }
  }

  function stepTitle(step: AccessStep): string {
    return step === "usage-access"
      ? t("settings.distractions.mobile.usageAccess")
      : t("settings.distractions.mobile.appBlocking");
  }

  onMount(() => {
    void refreshStatus();
    const refresh = (): void => {
      if (document.visibilityState === "visible") void refreshStatus();
    };
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  });
</script>

{#if missing.length > 0 || statusFailed}
  <section class="flex flex-col gap-3">
    <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.distractions.mobile.missingPermissions")}</h2>
    {#each missing as step (step)}
      <div class="flex flex-col gap-2 px-1 py-1">
        <div class="text-[0.866667rem] text-foreground">{stepTitle(step)}</div>
        <p class="text-[0.8rem] text-muted-foreground">{focusAccessBody(t, step, appLabel)}</p>
        <p class="text-[0.8rem] text-muted-foreground">{focusAccessDisclosure(t, step).join(" ")}</p>
        <div class="flex items-center justify-end gap-2">
          <button
            type="button"
            class={SETTINGS_SECONDARY_ICON_BUTTON_CLASS}
            aria-label={t("settings.distractions.mobile.showPermissionGuide", stepTitle(step))}
            onclick={() => { guideStep = step; }}
          ><Eye size={15} /></button>
          <button type="button" class={SETTINGS_PRIMARY_BUTTON_CLASS} onclick={() => void openSettings(step)}>
            {t("mobile.focusOnboarding.openSettings")}
          </button>
        </div>
      </div>
    {/each}
    {#if statusFailed}
      <Notice class="px-1 text-[0.8rem] leading-5" message={t("settings.distractions.mobile.permissionStatusError")} copy={false} onRetry={retryStatus} />
    {:else if openFailed}
      <p class="px-1 text-[0.8rem] text-destructive" role="alert">{t("mobile.focusOnboarding.openError")}</p>
    {/if}
  </section>
  <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>
{/if}

{#if shownGuide}
  {@const step = shownGuide}
  <FocusAccessGuideDialog
    {step}
    {appLabel}
    title={stepTitle(step)}
    onOpenSettings={() => void openSettings(step)}
    onClose={() => { guideStep = null; }}
  />
{/if}
