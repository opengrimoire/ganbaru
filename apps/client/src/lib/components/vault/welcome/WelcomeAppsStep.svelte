<script lang="ts">
  import Notice from "$lib/components/ui/Notice.svelte";
  import {
    desktopAppIdentity,
    distractionsBlockedAppList,
    distractionsEditProblemMessageKey,
    type DistractionsListedApp,
  } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS } from "$lib/vault/welcome-layout";
  import WelcomeAppsDesktop from "./WelcomeAppsDesktop.svelte";
  import WelcomeAppsPhone from "./WelcomeAppsPhone.svelte";
  import WelcomeStepHeader from "./WelcomeStepHeader.svelte";

  /**
   * The welcome screen that picks the apps to block: the categories, then the person's own apps and the exceptions.
   * A computer lays them out like the websites screen, and a phone lists them as rows that open sheets. Every change
   * saves as it is made.
   */
  const { t } = getLocalization();
  const distractions = getDistractions();
  const touch = BUILD_PLATFORM_PROFILE.shell === "mobile";

  const blocked = $derived(distractionsBlockedAppList(distractions.blockedMobileApps, distractions.blockedApps));

  /** Blocks `app`, which turns a rule that is off on again, or removes its rule. */
  function setBlocked(app: DistractionsListedApp, listed: boolean): void {
    if (app.platform === "mobile") {
      const known = distractions.blockedMobileApps.some((rule) => rule.packageName === app.identity);
      if (!listed) distractions.removeBlockedMobileApp(app.identity);
      else if (known) distractions.setBlockedMobileAppEnabled(app.identity, true);
      else distractions.addBlockedMobileApp(app.name, app.identity);
      return;
    }
    // A rule from another device can be stored under an identity that is not its name.
    const rule = distractions.blockedApps.find((candidate) => desktopAppIdentity(candidate.name) === app.identity);
    if (!listed) {
      if (rule) distractions.removeBlockedApp(rule.identity);
    } else if (rule) distractions.setBlockedAppEnabled(rule.identity, true);
    else distractions.addBlockedApp(app.name, app.matchNames);
  }

  function setException(app: DistractionsListedApp, listed: boolean): void {
    if (listed) distractions.addExceptionApps([app]);
    else distractions.removeExceptionApp(app.platform, app.identity);
  }
</script>

<section class="relative flex h-full flex-col">
  <div use:scrollEdgeFadeAction={{ edges: "bottom" }} class="onboarding-scroller min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
    <div class={cn(WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS, "flex flex-col gap-5 pb-4 @min-[860px]:pb-6")}>
      <WelcomeStepHeader headline={t("vaultSetup.apps.headline")} />

      <div class="flex min-w-0 flex-col gap-6">
        {#if distractions.editProblem}
          <Notice message={t(distractionsEditProblemMessageKey(distractions.editProblem))} />
        {/if}
        {#if touch}
          <WelcomeAppsPhone
            {blocked}
            onBlockedChange={setBlocked}
            exceptions={distractions.exceptionApps}
            onExceptionChange={setException}
          />
        {:else}
          <WelcomeAppsDesktop {blocked} onBlockedChange={setBlocked} />
        {/if}
      </div>
    </div>
  </div>
</section>
