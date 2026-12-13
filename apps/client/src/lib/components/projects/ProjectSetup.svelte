<script lang="ts">
  import { onDestroy } from "svelte";
  import SharedWithMeSection from "$lib/components/sharing/SharedWithMeSection.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import OnboardingNav from "$lib/components/vault/OnboardingNav.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import type { OwnProjectsEditor } from "$lib/vault/own-projects-editor.svelte";
  import { WELCOME_COLUMN_CLASS } from "$lib/vault/welcome-layout";
  import { loadWelcomeOwnProjectsStep } from "$lib/vault/welcome-own-projects-loader";

  /**
   * The welcome tour's projects screen for a vault without projects. It stays until what the person typed is saved, or
   * until projects arrive from another device before they type anything.
   */
  let {
    saving = $bindable(false),
    listsInvitations = false,
    onDone,
  }: {
    /** Whether the projects are being saved, while the surface around the screen should stay open. */
    saving?: boolean;
    /** Lists the shared projects still joining, for a surface that covers the place that shows them. */
    listsInvitations?: boolean;
    /** Runs once the vault has projects, with the first one the person added, or null when they came from elsewhere. */
    onDone: (projectId: string | null) => void;
  } = $props();

  const { t } = getLocalization();
  const projects = getProjects();

  /** `retrying` follows a save that stopped, which may have added some of the projects already. */
  let phase = $state<"editing" | "saving" | "retrying" | "done">("editing");
  let editor = $state.raw<OwnProjectsEditor | null>(null);
  let navHeight = $state(0);
  let loadAttempt = $state(0);
  const step = $derived.by(() => {
    void loadAttempt;
    return loadWelcomeOwnProjectsStep();
  });

  const rows = $derived(editor ? [null, ...editor.groups.map((group) => group.key)].flatMap((key) => editor?.rowsOf(key) ?? []) : []);
  const named = $derived(rows.some((row) => row.name.trim() !== ""));
  const untouched = $derived(
    phase === "editing"
    && !rows.some((row) => row.projectId === null && !editor?.isBlank(row))
    && !editor?.groups.some((group) => group.groupId === null),
  );

  onDestroy(() => editor?.dispose());

  $effect(() => {
    saving = phase === "saving";
  });

  $effect(() => {
    if (untouched && projects.projects.length > 0) finish(null);
  });

  function finish(projectId: string | null): void {
    phase = "done";
    onDone(projectId);
  }

  async function save(): Promise<void> {
    if (!editor || !named || phase === "saving" || phase === "done") return;
    phase = "saving";
    if (await editor.save()) finish(rows.find((row) => row.projectId !== null)?.projectId ?? null);
    else phase = "retrying";
  }
</script>

<div class="@container flex h-full min-h-0 flex-col" style:--onboarding-nav-height="{navHeight}px" data-project-setup>
  <div class="relative min-h-0 flex-1 overflow-hidden">
    <div class="absolute inset-0">
      {#await step}
        <Loading layout="fill" />
      {:then WelcomeOwnProjectsStep}
        <WelcomeOwnProjectsStep bind:editor onContinue={() => void save()} />
      {:catch}
        <div class="flex h-full p-6">
          <Notice layout="fill" message={t("common.viewLoadFailed", t("titleBar.tab.projects"))} onRetry={() => { loadAttempt += 1; }} />
        </div>
      {/await}
    </div>
  </div>
  {#if listsInvitations}
    <div class={cn(WELCOME_COLUMN_CLASS, "explorer-sidebar max-h-40 shrink-0 overflow-y-auto")} style="background: transparent">
      <SharedWithMeSection kinds={["project"]} isHere={() => false} onOpen={() => undefined} />
    </div>
  {/if}
  <OnboardingNav
    bind:height={navHeight}
    primary={{ label: t("vaultSetup.ownProjects.save"), onClick: () => void save(), disabled: !named || (editor?.nameTaken ?? false), busy: phase === "saving" }}
  />
</div>
