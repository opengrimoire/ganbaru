<script lang="ts">
  import { onDestroy, onMount, type Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { OwnProjectsEditor } from "$lib/vault/own-projects-editor.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import type { createPhoneApps } from "$lib/stores/phone-apps.svelte";
  import { loadWelcomeAgentsStep } from "$lib/vault/welcome-agents-loader";
  import { loadWelcomeAppsStep } from "$lib/vault/welcome-apps-loader";
  import { loadWelcomeExtensionStep } from "$lib/vault/welcome-extension-loader";
  import { loadWelcomeOwnLimitsStep } from "$lib/vault/welcome-own-limits-loader";
  import { loadWelcomeOwnProjectsStep } from "$lib/vault/welcome-own-projects-loader";
  import { loadWelcomeWebsitesStep } from "$lib/vault/welcome-websites-loader";
  import { loadWelcomeMusicTabStep } from "$lib/vault/welcome-music-tab-loader";
  import { clampWelcomeStep, welcomeProgress, welcomeStageSteps, type WelcomeStage, type WelcomeStep } from "$lib/vault/welcome-steps";
  import OnboardingNav, { type OnboardingNavPrimary } from "./OnboardingNav.svelte";
  import WelcomeAboutStep from "./welcome/WelcomeAboutStep.svelte";
  import WelcomeBlockingStep from "./welcome/WelcomeBlockingStep.svelte";
  import WelcomeCalendarStep from "./welcome/WelcomeCalendarStep.svelte";
  import WelcomeChatStep from "./welcome/WelcomeChatStep.svelte";
  import WelcomeLanguageStep from "./welcome/WelcomeLanguageStep.svelte";
  import WelcomeLimitsStep from "./welcome/WelcomeLimitsStep.svelte";
  import WelcomeMusicStep from "./welcome/WelcomeMusicStep.svelte";
  import WelcomeNotesStep from "./welcome/WelcomeNotesStep.svelte";
  import WelcomeProfileStep from "./welcome/WelcomeProfileStep.svelte";
  import WelcomeProjectsStep from "./welcome/WelcomeProjectsStep.svelte";
  import WelcomeQuickNotesStep from "./welcome/WelcomeQuickNotesStep.svelte";
  import WelcomeTasksStep from "./welcome/WelcomeTasksStep.svelte";

  /**
   * The welcome screens of one `stage`: the language and the data screen the shell draws in `data` before the vault
   * exists, or the feature tour once it is open. Every screen shares one navigation bar that stays in place at the
   * bottom while the screens change above it at once, so moving between them never shifts the buttons. The last
   * screen's primary action is `last`, such as the default location on the data screen; the shell's other data choices
   * sit in the data screen itself. `step` is bindable so a shell can start on a later screen or show the progress in
   * its own chrome; with `showStepDots`, the navigation shows it across every first-use screen instead. The tour's
   * first screen shows Back disabled, since the screens before it cannot be chosen again. With `replay`, the tour counts
   * its screens with their own dots, as a temporary entry to replay the onboarding tour during development.
   */
  let {
    stage,
    step = $bindable(0),
    showStepDots = true,
    data,
    last,
    lastBackDisabled = false,
    lastSecondary,
    replay = false,
    onDisplayNameSaved,
  }: {
    stage: WelcomeStage;
    step?: number;
    showStepDots?: boolean;
    /** The data screen, which the setup stage needs. */
    data?: Snippet;
    last: OnboardingNavPrimary;
    /** Keeps Back off the last screen while its action is running. */
    lastBackDisabled?: boolean;
    /** What the last screen shows above its primary action, such as why that action failed. */
    lastSecondary?: Snippet;
    /** Temporary entry to replay the onboarding tour during development. */
    replay?: boolean;
    /** Runs once the profile screen saved a new display name, where Notes may already hold the previous one. */
    onDisplayNameSaved?: () => Promise<unknown>;
  } = $props();

  const { t } = getLocalization();
  /** The apps that phones in sync shared with this computer, or `null` where the tour does not wait for them. */
  let phoneApps = $state.raw<ReturnType<typeof createPhoneApps> | null>(null);
  /** Whether the apps screen joined the tour of this computer, which it does not leave again. */
  let offersPhoneApps = $state(false);
  const steps = $derived(welcomeStageSteps(stage, BUILD_PLATFORM_PROFILE, offersPhoneApps));
  const index = $derived(clampWelcomeStep(stage, step, BUILD_PLATFORM_PROFILE, offersPhoneApps));
  const current = $derived(steps[index]);
  const onLast = $derived(index === steps.length - 1);
  let profileReady = $state(false);
  /** The projects typed on their screen, kept while the person moves between screens and saved as they leave it. */
  let ownProjects = $state.raw<OwnProjectsEditor | null>(null);
  const saving = $derived(ownProjects?.saving ?? false);
  onDestroy(() => ownProjects?.dispose());
  let navHeight = $state(0);
  /** Whether the screen still needs something before the person can move on. */
  const blocked = $derived(current === "profile" && !profileReady);
  /** A repeated project name turns Continue off, while Enter still saves and so goes to the name to correct. */
  const projectNameTaken = $derived(current === "ownProjects" && (ownProjects?.nameTaken ?? false));
  const progress = $derived(
    !showStepDots ? undefined : replay
      ? { index, count: steps.length }
      : welcomeProgress(stage, index, BUILD_PLATFORM_PROFILE, offersPhoneApps),
  );

  onMount(() => {
    if (stage !== "tour" || BUILD_PLATFORM_PROFILE.shell === "mobile") return;
    let stopped = false;
    let stopFollowing = (): void => {};
    void import("$lib/stores/phone-apps.svelte").then(({ createPhoneApps: create }) => {
      if (stopped) return;
      phoneApps = create();
      stopFollowing = phoneApps.follow();
    }).catch((error: unknown) => console.warn("The tour could not read the phone apps:", error));
    return () => {
      stopped = true;
      stopFollowing();
    };
  });

  // The screen joins only ahead of the person, so the screen they are on keeps its position.
  $effect(() => {
    if (!offersPhoneApps && phoneApps?.apps.length && index <= (steps as readonly WelcomeStep[]).indexOf("websites")) {
      offersPhoneApps = true;
    }
  });

  // Some screens load their own module, so the screen before each starts the load and Continue shows it at once.
  $effect(() => {
    if (nearing("websites")) preload(loadWelcomeWebsitesStep());
    if (nearing("apps")) preload(loadWelcomeAppsStep());
    if (nearing("ownLimits")) preload(loadWelcomeOwnLimitsStep());
    if (nearing("extension")) preload(loadWelcomeExtensionStep());
    if (nearing("musicTabs")) preload(loadWelcomeMusicTabStep());
    if (nearing("agents")) preload(loadWelcomeAgentsStep());
    if (nearing("ownProjects")) preload(loadWelcomeOwnProjectsStep());
  });

  function nearing(target: WelcomeStep): boolean {
    const targetIndex = (steps as readonly WelcomeStep[]).indexOf(target);
    return targetIndex !== -1 && index >= targetIndex - 1;
  }

  function preload(loading: Promise<unknown>): void {
    loading.catch((error: unknown) => {
      console.warn("Could not load the next welcome screen:", error);
    });
  }

  async function next(): Promise<void> {
    if (onLast || blocked || saving) return;
    const following = index + 1;
    if (current === "ownProjects" && ownProjects !== null && !await ownProjects.save()) return;
    step = following;
  }

  function back(): void {
    if (index > 0 && !saving) step = index - 1;
  }
</script>

<div class="@container flex h-full flex-col" style:--onboarding-nav-height="{navHeight}px">
  <div class="relative min-h-0 flex-1 overflow-hidden">
    <div class="absolute inset-0">
      {#if current === "data"}
        {@render data?.()}
      {:else if current === "language"}
        <WelcomeLanguageStep />
      {:else if current === "calendar"}
        <WelcomeCalendarStep />
      {:else if current === "blocking"}
        <WelcomeBlockingStep />
      {:else if current === "limits"}
        <WelcomeLimitsStep />
      {:else if current === "websites"}
        {#await loadWelcomeWebsitesStep() then WelcomeWebsitesStep}
          <WelcomeWebsitesStep />
        {/await}
      {:else if current === "apps"}
        {#await loadWelcomeAppsStep() then WelcomeAppsStep}
          <WelcomeAppsStep />
        {/await}
      {:else if current === "ownLimits"}
        {#await loadWelcomeOwnLimitsStep() then WelcomeOwnLimitsStep}
          <WelcomeOwnLimitsStep />
        {/await}
      {:else if current === "extension"}
        {#await loadWelcomeExtensionStep() then WelcomeExtensionStep}
          <WelcomeExtensionStep />
        {/await}
      {:else if current === "musicTabs"}
        {#await loadWelcomeMusicTabStep() then WelcomeMusicTabStep}
          <WelcomeMusicTabStep />
        {/await}
      {:else if current === "music"}
        <WelcomeMusicStep />
      {:else if current === "projects"}
        <WelcomeProjectsStep />
      {:else if current === "tasks"}
        <WelcomeTasksStep />
      {:else if current === "profile"}
        <WelcomeProfileStep bind:canContinue={profileReady} onContinue={next} {onDisplayNameSaved} />
      {:else if current === "ownProjects"}
        {#await loadWelcomeOwnProjectsStep() then WelcomeOwnProjectsStep}
          <WelcomeOwnProjectsStep bind:editor={ownProjects} onContinue={next} />
        {/await}
      {:else if current === "notes"}
        <WelcomeNotesStep />
      {:else if current === "quickNotes"}
        <WelcomeQuickNotesStep />
      {:else if current === "chat"}
        <WelcomeChatStep />
      {:else if current === "agents"}
        {#await loadWelcomeAgentsStep() then WelcomeAgentsStep}
          <WelcomeAgentsStep />
        {/await}
      {:else}
        <WelcomeAboutStep />
      {/if}
    </div>
  </div>

  <OnboardingNav
    bind:height={navHeight}
    primary={onLast ? last : { label: t("vaultSetup.continue"), onClick: next, disabled: blocked || projectNameTaken, busy: saving }}
    onBack={index > 0 ? back : undefined}
    backLocked={stage === "tour" && !replay}
    backDisabled={saving || (onLast && lastBackDisabled)}
    secondary={onLast ? lastSecondary : undefined}
    {progress}
  />
</div>
