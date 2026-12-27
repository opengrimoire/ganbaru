<script lang="ts">
  import type { ComponentProps } from "svelte";
  import ProjectPicturePicker from "$lib/components/projects/ProjectPicturePicker.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { DraftPicture } from "$lib/projects/draft-pictures.svelte";
  import ProjectNameDraftForm from "./ProjectNameDraftForm.svelte";

  /** The form that creates a project or a group: its picture and its name. */
  let {
    name = $bindable(),
    picture,
    onPictureChange,
    onPictureEditingChange = undefined,
    error = null,
    placeholder,
    mobileLayout = false,
    ...form
  }: Omit<ComponentProps<typeof ProjectNameDraftForm>, "leading"> & {
    picture: DraftPicture;
    onPictureChange: (picture: DraftPicture) => void;
    /** Receives whether the picture's panel, file picker, or crop dialog is open, so the surface around it stays. */
    onPictureEditingChange?: (editing: boolean) => void;
  } = $props();

  const { t } = getLocalization();
  const AVATAR_SIZE = 20;
  const TOUCH_AVATAR_SIZE = 40;

  let pictureError = $state<string | null>(null);
</script>

<ProjectNameDraftForm bind:name {placeholder} {mobileLayout} error={error ?? pictureError} {...form}>
  {#snippet leading()}
    <div class="flex shrink-0 items-center px-1">
      <ProjectPicturePicker
        {name}
        color={picture.color}
        image={picture.image}
        icon={picture.icon}
        label={t("projects.picture.edit", name.trim() || placeholder)}
        size={mobileLayout ? TOUCH_AVATAR_SIZE : AVATAR_SIZE}
        onChange={onPictureChange}
        onError={(message) => (pictureError = message)}
        onEditingChange={onPictureEditingChange}
      />
    </div>
  {/snippet}
</ProjectNameDraftForm>
