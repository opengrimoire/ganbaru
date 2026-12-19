<script lang="ts">
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { drawnPictureIcon } from "$lib/profile/picture-icon";
  import type { OwnGroupRow, OwnProjectRow, OwnProjectsEditor } from "$lib/vault/own-projects-editor.svelte";
  import { ONBOARDING_SECONDARY_BUTTON_CLASS } from "$lib/vault/welcome-layout";
  import WelcomePictureFields from "../WelcomePictureFields.svelte";
  import OwnPlaceAvatar from "./OwnPlaceAvatar.svelte";

  /** What the sheet of a project or group holds on touch: its picture and, for a project, its group. */
  let {
    editor,
    place,
    busy,
    onUpload,
    onAdjust,
    onNewGroup,
  }: {
    editor: OwnProjectsEditor;
    place: OwnProjectRow | OwnGroupRow;
    /** Whether an image is being picked. */
    busy: boolean;
    onUpload: () => void;
    onAdjust: () => void;
    /** Moves the project into a group yet to be named. */
    onNewGroup: () => void;
  } = $props();

  const { t } = getLocalization();
  const fieldId = $props.id();
  const AVATAR_SIZE = 72;
  const CHIP_CLASS = cn(ONBOARDING_SECONDARY_BUTTON_CLASS, "max-w-full");

  const project = $derived("groupKey" in place ? place : null);
  const name = $derived(place.name.trim());
</script>

{#snippet groupChip(group: OwnGroupRow | null)}
  {@const picked = project?.groupKey === (group?.key ?? null)}
  <button
    type="button"
    class={cn(CHIP_CLASS, picked && "border-foreground bg-accent")}
    aria-pressed={picked}
    onclick={() => editor.moveProject(place.key, group?.key ?? null)}
  >
    {#if group}<ProjectAvatar place={group} size={20} />{/if}
    <span class="truncate">{group ? group.name.trim() || t("projects.navigator.groupName") : t("projects.navigator.noGroup")}</span>
  </button>
{/snippet}

<WelcomePictureFields
  hasImage={place.image?.shown ?? false}
  iconChoice={{
    icon: drawnPictureIcon(place.icon, place.image?.shown ?? false),
    onChange: (name) => editor.setIcon(place.key, { name, shown: true }),
    onRemove: () => editor.removeIcon(place.key),
  }}
  color={place.color}
  {busy}
  {onUpload}
  {onAdjust}
  onRemove={() => editor.setImage(place.key, undefined)}
  onColorChange={(color) => editor.setColor(place.key, color)}
>
  {#snippet avatar()}
    <OwnPlaceAvatar {place} size={AVATAR_SIZE} />
  {/snippet}
  {#snippet title()}
    <p class={cn("truncate text-base font-semibold", name ? "text-foreground" : "text-muted-foreground")}>
      {name || t(project ? "projects.navigator.projectNamePlaceholder" : "projects.navigator.groupNamePlaceholder")}
    </p>
  {/snippet}
</WelcomePictureFields>

{#if project && !editor.isBlank(project)}
  <div class="flex min-w-0 flex-col gap-2" role="group" aria-labelledby="{fieldId}-group">
    <h2 id="{fieldId}-group" class="text-sm font-medium text-foreground">{t("projects.settings.group")}</h2>
    <div class="flex min-w-0 flex-wrap gap-2">
      {#if editor.groups.length > 0}
        {@render groupChip(null)}
        {#each editor.groupChoices(project) as group (group.key)}
          {@render groupChip(group)}
        {/each}
      {/if}
      <button type="button" class={CHIP_CLASS} onclick={onNewGroup}>
        <FolderPlus size={16} strokeWidth={1.75} class="shrink-0" aria-hidden="true" />
        <span class="truncate">{t("vaultSetup.ownProjects.newGroup")}</span>
      </button>
    </div>
  </div>
{/if}
