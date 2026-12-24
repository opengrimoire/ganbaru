<script lang="ts">
  import FolderX from "@lucide/svelte/icons/folder-x";
  import SharedWithMeSection from "$lib/components/sharing/SharedWithMeSection.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import ProjectCreatePrompt from "./ProjectCreatePrompt.svelte";

  let {
    mobileLayout = false,
    onProjectSelected,
  }: {
    mobileLayout?: boolean;
    onProjectSelected: () => void;
  } = $props();

  const projects = useProjects();
  const { t } = getLocalization();
</script>

<div
  class="flex h-full flex-col items-center justify-center gap-6 overflow-y-auto p-4 text-center"
  data-projects-first-use-state
>
  {#if projects.loadError}
    <Notice
      layout="fill"
      icon={FolderX}
      message={t("projects.loadFailed")}
      copy={projects.loadError}
      onRetry={() => projects.load()}
    />
  {:else if projects.loaded}
    <ProjectCreatePrompt {mobileLayout} onCreated={onProjectSelected} />
    <!-- Invitations still joining; a project that has joined is listed and replaces this state. -->
    <div class="explorer-sidebar w-full max-w-sm text-left" style="background: transparent">
      <SharedWithMeSection kinds={["project"]} isHere={() => false} onOpen={onProjectSelected} />
    </div>
  {/if}
</div>
