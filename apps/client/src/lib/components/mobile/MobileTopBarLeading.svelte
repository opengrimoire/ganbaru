<script lang="ts">
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { MOBILE_CHROME_AVATAR_SIZE, MOBILE_CHROME_ICON_SIZE } from "$lib/icon-sizing";
  import type { MobileProjectPicture } from "$lib/mobile/project-pictures";
  import { getMobileTopBarLeading } from "$lib/stores/mobile-top-bar.svelte";
  import type { WorkspaceTab } from "$lib/workspace-tabs/model";
  import { contextSwitcherKindIcon, workspaceTabIconProjectId, workspaceTabLabel } from "$lib/workspace-tabs/presentation";
  import MobileContextSwitcher from "./MobileContextSwitcher.svelte";

  /**
   * Draws the control the open workspace view supplies for the start of the phone's top bar. Until a view supplies one,
   * the same picture stands in its place without opening anything, so the bar is complete before the view loads.
   */
  let {
    tab,
    project,
  }: {
    tab: WorkspaceTab;
    /** The project the tab is inside, or null when it is inside none or it is not known yet. */
    project: MobileProjectPicture | null;
  } = $props();

  const { t } = getLocalization();
  const leading = getMobileTopBarLeading();
  const KindIcon = $derived(
    tab.location && workspaceTabIconProjectId(tab) === null ? contextSwitcherKindIcon(tab.location.kind) : null,
  );
</script>

{#if leading.current}
  {@render leading.current()}
{:else}
  <MobileContextSwitcher title={project?.name ?? workspaceTabLabel(tab, t)} expanded={false}>
    {#snippet icon()}
      {#if project}
        <ProjectAvatar place={project} size={MOBILE_CHROME_AVATAR_SIZE} />
      {:else if KindIcon}
        <KindIcon size={MOBILE_CHROME_ICON_SIZE} strokeWidth={1.5} />
      {/if}
    {/snippet}
  </MobileContextSwitcher>
{/if}
