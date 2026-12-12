<script lang="ts">
  import type { Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { loadWelcomeAgentsStep } from "$lib/vault/welcome-agents-loader";
  import { clampWelcomeStep, welcomeProgress, welcomeReplaySteps, welcomeStageSteps, type WelcomeStage } from "$lib/vault/welcome-steps";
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
   * first screen shows Back disabled, since the screens before it cannot be chosen again. With `replay`, the tour leaves
   * out the coding agents screen and counts its screens with their own dots, as a temporary entry to replay the onboarding
   * tour during development.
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
    /** Temporary entry to replay the onboarding tour during development, without the coding agents screen. */
    replay?: boolean;
    /** Runs once the profile screen saved a new display name, where Notes may already hold the previous one. */
    onDisplayNameSaved?: () => Promise<unknown>;
  } = $props();

  const { t } = getLocalization();
  const steps = $derived(replay ? welcomeReplaySteps() : welcomeStageSteps(stage));
  const index = $derived(replay ? clampReplayStep(step, steps.length) : clampWelcomeStep(stage, step));
  const current = $derived(steps[index]);
  const onLast = $derived(index === steps.length - 1);
  let profileReady = $state(false);
  /** Whether the screen still needs something before the person can move on. */
  const blocked = $derived(current === "profile" && !profileReady);
  const progress = $derived(
    !showStepDots ? undefined : replay ? { index, count: steps.length } : welcomeProgress(stage, index),
  );

  function clampReplayStep(value: number, count: number): number {
    return Number.isFinite(value) ? Math.min(count - 1, Math.max(0, Math.trunc(value))) : 0;
  }

  // The agents screen loads its own module, so the screen before it starts the load and Continue shows it at once.
  $effect(() => {
    const agentsIndex = steps.indexOf("agents");
    if (agentsIndex === -1 || index < agentsIndex - 1) return;
    loadWelcomeAgentsStep().catch((error: unknown) => {
      console.warn("Could not load the coding agents welcome screen:", error);
    });
  });

  function next(): void {
    if (!onLast && !blocked) step = index + 1;
  }

  function back(): void {
    if (index > 0) step = index - 1;
  }
</script>

<div class="@container flex h-full flex-col">
  <!-- The soft keyboard covers the navigation, and only the screen above it shortens so a focused field stays visible. -->
  <div class="relative max-h-[calc(100%-var(--page-keyboard-inset))] min-h-0 flex-1 overflow-hidden">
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
      {:else if current === "music"}
        <WelcomeMusicStep />
      {:else if current === "projects"}
        <WelcomeProjectsStep />
      {:else if current === "tasks"}
        <WelcomeTasksStep />
      {:else if current === "profile"}
        <WelcomeProfileStep bind:canContinue={profileReady} onContinue={next} {onDisplayNameSaved} />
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
    primary={onLast ? last : { label: t("vaultSetup.continue"), onClick: next, disabled: blocked }}
    onBack={index > 0 ? back : undefined}
    backLocked={stage === "tour" && !replay}
    backDisabled={onLast && lastBackDisabled}
    secondary={onLast ? lastSecondary : undefined}
    {progress}
  />
</div>
