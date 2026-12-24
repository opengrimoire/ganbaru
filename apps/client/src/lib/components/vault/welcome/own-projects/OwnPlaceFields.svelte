<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { drawnPictureIcon } from "$lib/profile/picture-icon";
  import type { OwnGroupRow, OwnProjectRow, OwnProjectsEditor } from "$lib/vault/own-projects-editor.svelte";
  import WelcomePictureFields from "../WelcomePictureFields.svelte";
  import OwnPlaceAvatar from "./OwnPlaceAvatar.svelte";

  /** What the sheet of a project or group holds on touch: its picture. */
  let {
    editor,
    place,
    busy,
    onUpload,
    onAdjust,
  }: {
    editor: OwnProjectsEditor;
    place: OwnProjectRow | OwnGroupRow;
    /** Whether an image is being picked. */
    busy: boolean;
    onUpload: () => void;
    onAdjust: () => void;
  } = $props();

  const { t } = getLocalization();
  const AVATAR_SIZE = 72;

  const isProject = $derived("groupKey" in place);
  const name = $derived(place.name.trim());
</script>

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
      {name || t(isProject ? "projects.navigator.projectNamePlaceholder" : "projects.navigator.groupNamePlaceholder")}
    </p>
  {/snippet}
</WelcomePictureFields>
