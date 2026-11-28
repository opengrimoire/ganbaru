<script lang="ts">
  import { untrack } from "svelte";
  import { loadScopeAccess, type ScopeAccess, type ScopeSharingState } from "$lib/api/collaboration";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import ShareEntry from "$lib/components/sharing/ShareEntry.svelte";
  import { buildAccessView, groupAccessRows, projectGuests, type AccessRow, type GuestRow } from "$lib/components/sharing/access-list";
  import type { AccessRead } from "$lib/components/sharing/access-read";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import ProjectSettingsSectionHeading from "./ProjectSettingsSectionHeading.svelte";

  /**
   * The project's members: the Share entry beside the heading, and for a shared project the people grouped by whether
   * they have access, were asked and have not joined yet, or lost access, then the guests who reach only items inside
   * the project that were shared on their own. The Share dialog owns every change; this list only shows who is there,
   * and the section stays hidden where the project can't be shared from this device.
   */
  let {
    projectId,
    projectName,
  }: {
    projectId: string;
    projectName: string;
  } = $props();

  const AVATAR_SIZE = 22;

  const localization = getLocalization();
  const { t } = localization;
  const mobileLayout = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const people = getProjectPeople();
  let visible = $state(false);
  let sharing = $state<ScopeSharingState | null>(null);
  const shared = $derived(sharing === "shared");

  $effect(() => {
    if (visible && shared) people.ensure(projectId);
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

  /**
   * The read of the project's guests, made from the access of each item inside it that was shared on its own and has
   * people besides its owner. It belongs to the project and the access it was made from and carries its token, so a
   * late answer never lands on a newer read; a reload of the same project keeps the last guests on screen.
   */
  type GuestsRead =
    | { phase: "idle" }
    | { phase: "loading"; projectId: string; project: ScopeAccess; token: number; previous: GuestRow[] | null }
    | { phase: "loaded"; projectId: string; project: ScopeAccess; guests: GuestRow[] }
    | { phase: "failed"; projectId: string; project: ScopeAccess };

  let guestsRead = $state.raw<GuestsRead>({ phase: "idle" });
  let nextGuestsToken = 0;

  async function loadGuests(target: string, project: ScopeAccess): Promise<boolean> {
    const token = ++nextGuestsToken;
    const sameProject = guestsRead.phase !== "idle" && guestsRead.projectId === target;
    const previous = !sameProject ? null : guestsRead.phase === "loaded" ? guestsRead.guests : guestsRead.phase === "loading" ? guestsRead.previous : null;
    guestsRead = { phase: "loading", projectId: target, project, token, previous };
    const items = project.earlierShares.filter((share) => share.others > 0);
    try {
      const sources = await Promise.all(
        items.map(async (share) => ({ title: share.title, access: await loadScopeAccess({ kind: share.kind, rootKey: share.rootKey }) })),
      );
      if (guestsRead.phase !== "loading" || guestsRead.token !== token) return false;
      guestsRead = { phase: "loaded", projectId: target, project, guests: projectGuests(project, sources) };
      return true;
    } catch (error: unknown) {
      console.error("Load the project guests failed", error);
      if (guestsRead.phase !== "loading" || guestsRead.token !== token) return false;
      guestsRead = { phase: "failed", projectId: target, project };
      return false;
    }
  }

  // Each new answer for the project's access, such as one after a sharing change, reads the guests again.
  $effect(() => {
    const project = view.phase === "ready" && view.access.sharing === "shared" ? view.access : null;
    const target = projectId;
    if (project === null) return;
    untrack(() => {
      if (guestsRead.phase !== "idle" && guestsRead.projectId === target && guestsRead.project === project) return;
      void loadGuests(target, project);
    });
  });

  /** The guests read as this project sees it: a read made for another project reads as idle. */
  const shownGuestsRead = $derived<GuestsRead>(guestsRead.phase !== "idle" && guestsRead.projectId === projectId ? guestsRead : { phase: "idle" });
  const guests = $derived(
    shownGuestsRead.phase === "loaded" ? shownGuestsRead.guests : shownGuestsRead.phase === "loading" ? shownGuestsRead.previous : null,
  );

  function retryGuests(): Promise<boolean> {
    return shownGuestsRead.phase === "idle" ? Promise.resolve(false) : loadGuests(shownGuestsRead.projectId, shownGuestsRead.project);
  }

  function rowName(row: AccessRow): string {
    if (row.isSelf) return t("contacts.you");
    return row.name ?? t("collaboration.share.unknownPerson");
  }

  function guestName(guest: GuestRow): string {
    if (guest.isSelf) return t("contacts.you");
    return guest.name ?? t("collaboration.share.unknownPerson");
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

{#snippet personRow(personKey: string, name: string, hue: number, isSelf: boolean, detail: string)}
  <li class="flex min-h-(--control-height) min-w-0 items-center gap-2 px-1.5">
    <SharePersonAvatar {personKey} {name} {hue} {isSelf} size={AVATAR_SIZE} />
    <span class="min-w-0 flex-1 truncate text-[0.8rem]">{name}</span>
    <span class="max-w-1/2 shrink-0 truncate text-panel-detail text-muted-foreground" title={detail}>{detail}</span>
  </li>
{/snippet}

<!-- The entry's button sits beside the heading; the member list and a failed read wrap onto their own lines below. -->
<section class="flex flex-wrap items-center gap-x-1 gap-y-2" hidden={!visible}>
  <div class="min-w-0 flex-1">
    <ProjectSettingsSectionHeading label={t("projects.settings.members.heading")} />
  </div>
  <ShareEntry
    scope={{ kind: "project", rootKey: projectId }}
    title={projectName}
    {mobileLayout}
    avatars={!mobileLayout && !shared}
    bind:visible
    bind:sharing
    labeled
    iconSize={14}
    buttonClass={(open) => `flex min-h-(--control-height) shrink-0 items-center rounded-md px-1.5 text-[0.733333rem] text-muted-foreground hover:bg-accent hover:text-foreground${open ? " bg-accent text-foreground" : ""}`}
  />
  {#if shared}
    {#if view.phase === "loading"}
      <div class="basis-full">
        <Loading layout="rows" rows={2} label={t("projects.settings.members.loading")} />
      </div>
    {:else if view.phase === "failed"}
      <div class="basis-full">
        <Notice message={t("projects.settings.members.readFailed")} onRetry={() => people.reload(projectId)} />
      </div>
    {:else}
      <div class="flex basis-full flex-col gap-2">
        {#each groups as group (group.kind)}
          <div class="flex flex-col gap-0.5">
            <h4 class="menu-label">{t(`projects.settings.members.groups.${group.kind}`)}</h4>
            <ul class="flex flex-col">
              {#each group.rows as row (row.key)}
                {@render personRow(row.personKey, rowName(row), row.hue, row.isSelf, rowDetail(row))}
              {/each}
            </ul>
          </div>
        {/each}
        {#if shownGuestsRead.phase === "failed"}
          <Notice message={t("projects.settings.members.guestsFailed")} onRetry={retryGuests} />
        {:else if guests === null}
          <Loading layout="rows" rows={1} label={t("projects.settings.members.loadingGuests")} />
        {:else if guests.length > 0}
          <div class="flex flex-col gap-0.5">
            <h4 class="menu-label">{t("projects.settings.members.groups.guests")}</h4>
            <ul class="flex flex-col">
              {#each guests as guest (guest.personKey)}
                {@render personRow(guest.personKey, guestName(guest), guest.hue, guest.isSelf, t("projects.settings.members.guestItems", formatList(localization.locale, guest.items)))}
              {/each}
            </ul>
          </div>
        {/if}
      </div>
    {/if}
  {/if}
</section>
