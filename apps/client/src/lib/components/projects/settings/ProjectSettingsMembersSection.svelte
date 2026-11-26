<script lang="ts">
  import ShareEntry from "$lib/components/sharing/ShareEntry.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import ProjectSettingsSectionHeading from "./ProjectSettingsSectionHeading.svelte";

  /**
   * The project's Share entry. The Share dialog owns who has access; this section only opens it, and the entry stays
   * hidden where the project can't be shared from this device.
   */
  let {
    projectId,
    projectName,
  }: {
    projectId: string;
    projectName: string;
  } = $props();

  const { t } = getLocalization();
  const mobileLayout = BUILD_PLATFORM_PROFILE.shell === "mobile";
  let visible = $state(false);
</script>

<section class="flex items-center justify-between gap-2" hidden={!visible}>
  <ProjectSettingsSectionHeading label={t("projects.settings.members.heading")} />
  <div class="flex min-w-0 items-center gap-1">
    <ShareEntry
      scope={{ kind: "project", rootKey: projectId }}
      title={projectName}
      {mobileLayout}
      bind:visible
      labeled
      iconSize={14}
      buttonClass={(open) => `flex min-h-(--control-height) shrink-0 items-center rounded-md px-1.5 text-[0.733333rem] text-muted-foreground hover:bg-accent hover:text-foreground${open ? " bg-accent text-foreground" : ""}`}
    />
  </div>
</section>
