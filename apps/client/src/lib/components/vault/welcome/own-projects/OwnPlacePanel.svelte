<script lang="ts">
  import PicturePanel from "$lib/components/ui/PicturePanel.svelte";
  import { drawnPictureIcon } from "$lib/profile/picture-icon";
  import type { OwnGroupRow, OwnProjectRow, OwnProjectsEditor } from "$lib/vault/own-projects-editor.svelte";

  /** The panel a project or group opens from its picture on desktop: its picture. */
  let {
    editor,
    place,
    anchor,
    label,
    busy,
    onUpload,
    onAdjust,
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
    onClose: () => void;
  } = $props();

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
</script>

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
/>
