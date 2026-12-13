<script lang="ts" module>
  import type { ProjectListKey } from "$lib/projects/lists";

  /** A choice of group, or of no group, for the project. */
  export interface ProjectListOption {
    value: ProjectListKey;
    label: string;
  }
</script>

<script lang="ts">
  import Star from "@lucide/svelte/icons/star";
  import type { EventColor } from "$lib/calendar/types";
  import { useProjects } from "$lib/stores/projects.svelte";
  import ProjectFieldConflict from "$lib/components/projects/conflicts/ProjectFieldConflict.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { moveTextInputCaretToPointer } from "$lib/utils/text-input-caret";
  import type { PictureIcon } from "$lib/profile/picture-icon";
  import type { ProjectImage, ProjectLifecycleStatus } from "$lib/projects/types";
  import { projectListGroupId, projectListKey } from "$lib/projects/lists";
  import ProjectPicturePicker from "$lib/components/projects/ProjectPicturePicker.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import ProjectSettingsSectionHeading from "./ProjectSettingsSectionHeading.svelte";

  type SelectOption = { value: string; label: string };

  let {
    projectId,
    projectNameDraft = $bindable<string>(),
    projectGroupDraft = $bindable<string | null>(),
    projectStatusDraft = $bindable<ProjectLifecycleStatus>(),
    projectColorDraft = $bindable<EventColor | undefined>(),
    projectImageDraft = $bindable<ProjectImage | undefined>(),
    projectIconDraft = $bindable<PictureIcon | undefined>(),
    projectGroupOptions,
    lifecycleOptions,
    projectEditable = true,
    setLifecycleStatus,
  }: {
    projectId: string;
    projectNameDraft: string;
    /** The chosen group, or `null` for no group. */
    projectGroupDraft: string | null;
    projectStatusDraft: ProjectLifecycleStatus;
    projectColorDraft: EventColor | undefined;
    projectImageDraft: ProjectImage | undefined;
    projectIconDraft: PictureIcon | undefined;
    projectGroupOptions: ProjectListOption[];
    lifecycleOptions: SelectOption[];
    /** Whether the viewer may change the shared project's name, lifecycle, and picture; the group stays personal. */
    projectEditable?: boolean;
    setLifecycleStatus: (value: string) => void;
  } = $props();

  const { t } = getLocalization();
  const projects = useProjects();
  const starred = $derived(projects.isProjectStarred(projectId));

  let pictureError = $state<string | null>(null);

  function chooseGroup(value: string): void {
    const option = projectGroupOptions.find((candidate) => candidate.value === value);
    if (option) projectGroupDraft = projectListGroupId(option.value);
  }
</script>

<section class="flex flex-col gap-2">
  <div class="h-px bg-border/70" aria-hidden="true"></div>
  <div class="flex flex-col gap-1.5">
    <div class="flex min-w-0 items-center gap-1">
      <div class="min-w-0 flex-1">
        <ProjectSettingsSectionHeading label={t("projects.settings.identity")} />
      </div>
      <!-- Favorites are personal and take effect at once, so the button stays outside the settings draft. -->
      <button
        type="button"
        class="row-text-action"
        aria-pressed={starred}
        data-project-settings-favorite
        onclick={() => projects.setProjectStarred(projectId, !starred)}
      >
        <Star size={13} class={starred ? "fill-current text-primary" : undefined} />
        <span>{starred ? t("common.removeFromFavorites") : t("common.addToFavorites")}</span>
      </button>
    </div>
    <div class="flex flex-col gap-1.5">
      <div class="flex items-center justify-between gap-4 px-1 py-1 max-[480px]:flex-col max-[480px]:items-stretch max-[480px]:gap-2">
        <span class="min-w-0 flex-1 text-[0.866667rem] text-foreground">{t("projects.settings.name")}</span>
        <input
          bind:value={projectNameDraft}
          disabled={!projectEditable}
          aria-label={t("projects.settings.name")}
          class="field w-44 min-w-0 px-2.5 text-left font-medium text-foreground disabled:opacity-100 max-[480px]:w-full"
          onpointerdown={moveTextInputCaretToPointer}
        />
      </div>

      <ProjectFieldConflict
        {projectId}
        target="project"
        id={projectId}
        field="name"
        onResolved={(text) => { projectNameDraft = text; }}
      />

      <div class="flex items-center justify-between gap-4 px-1 py-1">
        <span class="min-w-0 flex-1 text-[0.866667rem] text-foreground">{t("projects.settings.picture")}</span>
        <ProjectPicturePicker
          name={projectNameDraft}
          color={projectColorDraft ?? null}
          image={projectImageDraft}
          icon={projectIconDraft}
          label={t("projects.picture.edit", projectNameDraft)}
          disabled={!projectEditable}
          onChange={({ color, image, icon }) => {
            projectColorDraft = color ?? undefined;
            projectImageDraft = image;
            projectIconDraft = icon;
          }}
          onError={(message) => { pictureError = message; }}
        />
      </div>
      {#if pictureError}
        <Notice class="px-1 text-[0.8rem]" message={pictureError} onDismiss={() => { pictureError = null; }} />
      {/if}

      <Select
        label={t("projects.settings.group")}
        value={projectListKey(projectGroupDraft)}
        options={projectGroupOptions}
        onChange={chooseGroup}
        class="w-44"
      />

      <Select
        label={t("projects.settings.lifecycle")}
        value={projectStatusDraft}
        options={lifecycleOptions}
        disabled={!projectEditable}
        onChange={setLifecycleStatus}
        class="w-44"
      />
    </div>
  </div>
</section>
