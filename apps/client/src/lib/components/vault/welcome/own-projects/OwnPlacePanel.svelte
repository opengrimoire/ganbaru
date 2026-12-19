<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import PicturePanel from "$lib/components/ui/PicturePanel.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { drawnPictureIcon } from "$lib/profile/picture-icon";
  import type { OwnGroupRow, OwnProjectRow, OwnProjectsEditor } from "$lib/vault/own-projects-editor.svelte";

  /** The panel a project or group opens from its picture on desktop: its picture and, for a project, its group. */
  let {
    editor,
    place,
    anchor,
    label,
    busy,
    onUpload,
    onAdjust,
    onNewGroup,
    onMoved,
    onClose,
  }: {
    editor: OwnProjectsEditor;
    place: OwnProjectRow | OwnGroupRow;
    anchor: HTMLElement;
    label: string;
    /** Whether an image is being picked. */
    busy: boolean;
    onUpload: () => void;
    onAdjust: () => void;
    /** Moves the project into a group yet to be named. */
    onNewGroup: () => void;
    /** Runs once a group is picked, since the project's picture, and so the anchor, may be elsewhere now. */
    onMoved: () => void;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  const fieldId = $props.id();
  const project = $derived("groupKey" in place ? place : null);

  function removeImage(): void {
    editor.setImage(place.key, undefined);
    closeWhenBlank();
  }

  function changeIcon(name: string, shown: boolean): void {
    editor.setIcon(place.key, { name, shown });
    closeWhenBlank();
  }

  /** An unnamed project without an image or an icon is the empty row again, which has no picture to edit. */
  function closeWhenBlank(): void {
    if (project && editor.isBlank(project)) onClose();
  }

  function moveTo(group: OwnGroupRow | null): void {
    editor.moveProject(place.key, group?.key ?? null);
    onMoved();
  }
</script>

{#snippet groupRow(group: OwnGroupRow | null)}
  {@const picked = project?.groupKey === (group?.key ?? null)}
  <button type="button" class="menu-item" aria-pressed={picked} onclick={() => moveTo(group)}>
    {#if group}<ProjectAvatar place={group} size={16} />{/if}
    <span class="min-w-0 flex-1 truncate">
      {group ? group.name.trim() || t("projects.navigator.groupName") : t("projects.navigator.noGroup")}
    </span>
    {#if picked}<Check strokeWidth={2} aria-hidden="true" />{/if}
  </button>
{/snippet}

<PicturePanel
  {anchor}
  {label}
  align="start"
  hasImage={place.image !== undefined}
  useImage={place.image?.shown ?? false}
  iconChoice={{
    icon: place.icon?.name ?? null,
    shown: drawnPictureIcon(place.icon, place.image?.shown ?? false) !== null,
    onChange: changeIcon,
  }}
  color={place.color}
  {busy}
  {onUpload}
  {onAdjust}
  onRemove={removeImage}
  onUseImageChange={(shown) => { if (place.image) editor.setImage(place.key, { ...place.image, shown }); }}
  onColorChange={(color) => editor.setColor(place.key, color)}
  {onClose}
>
  {#if project}
    <div class="menu-separator" aria-hidden="true"></div>
    <div role="group" aria-labelledby="{fieldId}-group">
      <p id="{fieldId}-group" class="menu-label">{t("projects.settings.group")}</p>
      {#if editor.groups.length > 0}
        {@render groupRow(null)}
        {#each editor.groupChoices(project) as group (group.key)}
          {@render groupRow(group)}
        {/each}
      {/if}
      <button type="button" class="menu-item" onclick={onNewGroup}>
        <FolderPlus strokeWidth={1.75} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("vaultSetup.ownProjects.newGroup")}</span>
      </button>
    </div>
  {/if}
</PicturePanel>
