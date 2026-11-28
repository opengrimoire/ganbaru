<script lang="ts">
  import type { ScopeAccess } from "$lib/api/collaboration";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import ShareEntry from "$lib/components/sharing/ShareEntry.svelte";
  import { buildAccessView, groupAccessRows, type AccessRow } from "$lib/components/sharing/access-list";
  import type { AccessRead } from "$lib/components/sharing/access-read";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import ProjectSettingsSectionHeading from "./ProjectSettingsSectionHeading.svelte";

  /**
   * The project's members: the Share entry beside the heading, and for a shared project the people grouped by whether
   * they have access, were asked and have not joined yet, or lost access. The Share dialog owns every change; this list
   * only shows who is there, and the section stays hidden where the project can't be shared from this device.
   */
  let {
    projectId,
    projectName,
  }: {
    projectId: string;
    projectName: string;
  } = $props();

  const AVATAR_SIZE = 22;

  const { t } = getLocalization();
  const mobileLayout = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const people = getProjectPeople();
  let visible = $state(false);

  $effect(() => {
    if (visible) people.ensure(projectId);
  });

  /** What the list shows for the project's access read: the last answer stays while a reload runs. */
  type MembersView = { phase: "loading" } | { phase: "failed" } | { phase: "ready"; access: ScopeAccess };

  function membersView(read: AccessRead): MembersView {
    if (read.phase === "loaded") return { phase: "ready", access: read.access };
    if (read.phase === "loading" && read.previous?.kind === "access") return { phase: "ready", access: read.previous.access };
    if (read.phase === "failed" || (read.phase === "loading" && read.previous?.kind === "failure")) return { phase: "failed" };
    return { phase: "loading" };
  }

  const view = $derived(membersView(people.read(projectId)));
  const groups = $derived(view.phase === "ready" && view.access.sharing === "shared" ? groupAccessRows(buildAccessView(view.access).rows) : []);

  function rowName(row: AccessRow): string {
    if (row.isSelf) return t("contacts.you");
    return row.name ?? t("collaboration.share.unknownPerson");
  }

  function rowDetail(row: AccessRow): string {
    switch (row.kind) {
      case "owner":
        return t("collaboration.share.status.owner");
      case "pending":
        return t("collaboration.share.status.joining");
      case "invited":
        return t("collaboration.share.status.invited");
      case "expired":
        return t("collaboration.share.status.expired");
      case "direct":
      case "inherited":
        return row.level === null ? t("collaboration.share.status.custom") : t(`collaboration.share.level.${row.level}`);
    }
  }
</script>

<!-- The entry's avatars and button sit beside the heading; the member list and a failed read wrap onto their own lines below. -->
<section class="flex flex-wrap items-center gap-x-1 gap-y-2" hidden={!visible}>
  <div class="min-w-0 flex-1">
    <ProjectSettingsSectionHeading label={t("projects.settings.members.heading")} />
  </div>
  <ShareEntry
    scope={{ kind: "project", rootKey: projectId }}
    title={projectName}
    {mobileLayout}
    bind:visible
    labeled
    iconSize={14}
    buttonClass={(open) => `flex min-h-(--control-height) shrink-0 items-center rounded-md px-1.5 text-[0.733333rem] text-muted-foreground hover:bg-accent hover:text-foreground${open ? " bg-accent text-foreground" : ""}`}
  />
  {#if view.phase === "loading"}
    <div class="basis-full">
      <Loading layout="rows" rows={2} label={t("projects.settings.members.loading")} />
    </div>
  {:else if view.phase === "failed"}
    <div class="basis-full">
      <Notice message={t("projects.settings.members.readFailed")} onRetry={() => people.reload(projectId)} />
    </div>
  {:else if groups.length > 0}
    <div class="flex basis-full flex-col gap-2">
      {#each groups as group (group.kind)}
        <div class="flex flex-col gap-0.5">
          <h4 class="menu-label">{t(`projects.settings.members.groups.${group.kind}`)}</h4>
          <ul class="flex flex-col">
            {#each group.rows as row (row.key)}
              <li class="flex min-h-(--control-height) min-w-0 items-center gap-2 px-1.5">
                <SharePersonAvatar personKey={row.personKey} name={rowName(row)} hue={row.hue} isSelf={row.isSelf} size={AVATAR_SIZE} />
                <span class="min-w-0 flex-1 truncate text-[0.8rem]">{rowName(row)}</span>
                <span class="shrink-0 truncate text-panel-detail text-muted-foreground">{rowDetail(row)}</span>
              </li>
            {/each}
          </ul>
        </div>
      {/each}
    </div>
  {/if}
</section>
