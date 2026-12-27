<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import { isProjectNameTakenError } from "$lib/api/projects";
  import ProjectCreateForm from "$lib/components/projects/pickers/ProjectCreateForm.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { createDraftPictures } from "$lib/projects/draft-pictures.svelte";
  import { isProjectNameTaken } from "$lib/projects/text";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";

  /** Offers the first project of a vault without projects, created outside every group and selected in the current pane. */
  let {
    mobileLayout = false,
    onCreated,
  }: {
    mobileLayout?: boolean;
    /** Runs once the new project is selected. */
    onCreated?: () => void;
  } = $props();

  type CreateState =
    | { phase: "idle" }
    | { phase: "editing"; failure: "name_taken" | "failed" | null }
    | { phase: "creating" };

  const projects = useProjects();
  const { t } = getLocalization();

  let createState = $state.raw<CreateState>({ phase: "idle" });
  let name = $state("");
  const draftPictures = createDraftPictures<"project">(() => projects.automaticColor());
  const failure = $derived(createState.phase === "editing" ? createState.failure : null);
  const nameTaken = $derived(failure === "name_taken" || isProjectNameTaken(projects.projects, null, name));

  async function submit(): Promise<void> {
    if (createState.phase !== "editing" || !name.trim() || isProjectNameTaken(projects.projects, null, name)) return;
    createState = { phase: "creating" };
    try {
      await draftPictures.submit("project", ({ color, ...picture }) =>
        projects.addProject(null, name.trim(), color, picture));
    } catch (error: unknown) {
      console.error("Failed to create the first project", error);
      createState = { phase: "editing", failure: isProjectNameTakenError(error) ? "name_taken" : "failed" };
      return;
    }
    createState = { phase: "idle" };
    name = "";
    onCreated?.();
  }
</script>

<div class="flex w-full max-w-sm flex-col items-center gap-3 text-center text-sm text-muted-foreground" data-project-create-prompt>
  <p>{t("projects.navigator.empty")}</p>
  {#if createState.phase === "idle"}
    <button
      type="button"
      class={cn(
        "inline-flex shrink-0 items-center justify-center gap-1.5 bg-primary text-sm font-semibold text-primary-foreground",
        mobileLayout ? "min-h-12 rounded-xl px-5 active:opacity-85" : "h-9 rounded-md px-3.5 transition-colors hover:bg-primary/90",
      )}
      onclick={() => {
        createState = { phase: "editing", failure: null };
      }}
    >
      <Plus size={16} strokeWidth={2.25} aria-hidden="true" />
      {t("projects.navigator.createProject")}
    </button>
  {:else}
    <div class="w-full text-left" inert={createState.phase === "creating"}>
      <ProjectCreateForm
        picture={draftPictures.get("project")}
        onPictureChange={(picture) => draftPictures.set("project", picture)}
        bind:name={() => name, (value) => {
          name = value;
          if (failure) createState = { phase: "editing", failure: null };
        }}
        placeholder={t("projects.navigator.projectNamePlaceholder")}
        error={nameTaken ? t("projects.navigator.ungroupedProjectNameTaken") : null}
        {mobileLayout}
        onSubmit={() => void submit()}
        onCancel={() => {
          createState = { phase: "idle" };
        }}
      />
      {#if failure === "failed"}
        <Notice class="mt-2" message={t("projects.navigator.projectCreateFailed")} onRetry={submit} />
      {/if}
    </div>
  {/if}
</div>
