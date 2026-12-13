<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { EventColor } from "$lib/calendar/types";
  import ProjectPicturePicker from "$lib/components/projects/ProjectPicturePicker.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { normalizeProjectName } from "$lib/projects/text";
  import type { ProjectPicture } from "$lib/projects/image";
  import type { ProjectGroup } from "$lib/projects/types";
  import { getProjects } from "$lib/stores/projects.svelte";

  /**
   * Visible project groups in sidebar order, each with its picture, renamed in place or deleted after a confirmation
   * that names how many projects move outside every group.
   */
  const { t } = getLocalization();
  const projects = getProjects();

  const groups = $derived(projects.visibleGroups());

  let renamingGroupId = $state<string | null>(null);
  let nameDraft = $state("");
  let nameInput = $state<HTMLInputElement | null>(null);
  let deleteCandidate = $state<ProjectGroup | null>(null);
  /** Groups with a rename or delete in flight; each settles on its own, so one finishing never frees another. */
  let pendingGroupIds = $state.raw<ReadonlySet<string>>(new Set());
  let actionError = $state<string | null>(null);

  /**
   * Marks a group as busy while its rename or delete runs, or frees it once that action settles.
   *
   * @param groupId - The group.
   * @param pending - Whether an action for the group is in flight.
   */
  function setGroupPending(groupId: string, pending: boolean): void {
    const next = new Set(pendingGroupIds);
    if (pending) next.add(groupId);
    else next.delete(groupId);
    pendingGroupIds = next;
  }

  /** Counts every project of the group, including hidden and archived ones, since all of them leave the group. */
  function projectCount(group: ProjectGroup): number {
    return projects.projectsForGroupIncludingInactive(group.id).length;
  }

  function beginRename(group: ProjectGroup): void {
    renamingGroupId = group.id;
    nameDraft = group.name;
    actionError = null;
    void tick().then(() => {
      nameInput?.focus();
      nameInput?.select();
    });
  }

  function cancelRename(): void {
    renamingGroupId = null;
  }

  /** Saves a changed, non-empty name; an empty or unchanged draft keeps the current name. */
  async function commitRename(group: ProjectGroup): Promise<void> {
    if (renamingGroupId !== group.id) return;
    renamingGroupId = null;
    const name = normalizeProjectName(nameDraft);
    if (!name || name === group.name) return;
    setGroupPending(group.id, true);
    try {
      await projects.updateGroup(group, { name });
    } catch (error: unknown) {
      actionError = userErrorMessage(error, t("projects.navigator.groupSaveFailed"));
    } finally {
      setGroupPending(group.id, false);
    }
  }

  /** Saves a new picture as soon as it changes. */
  async function savePicture(
    group: ProjectGroup,
    picture: ProjectPicture & { color: EventColor | null },
  ): Promise<void> {
    setGroupPending(group.id, true);
    actionError = null;
    try {
      await projects.updateGroup(group, { color: picture.color ?? undefined, image: picture.image, icon: picture.icon });
    } catch (error: unknown) {
      actionError = userErrorMessage(error, t("projects.picture.updateFailed"));
    } finally {
      setGroupPending(group.id, false);
    }
  }

  function handleNameKeydown(event: KeyboardEvent, group: ProjectGroup): void {
    if (event.key === "Enter") {
      event.preventDefault();
      void commitRename(group);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancelRename();
    }
  }

  async function confirmDelete(): Promise<void> {
    const group = deleteCandidate;
    deleteCandidate = null;
    if (!group) return;
    setGroupPending(group.id, true);
    actionError = null;
    try {
      await projects.removeGroup(group);
    } catch (error: unknown) {
      actionError = userErrorMessage(error, t("projects.navigator.groupDeleteFailed"));
    } finally {
      setGroupPending(group.id, false);
    }
  }

  onMount(() => {
    void projects.ensureLoaded();
  });
</script>

<section class="flex flex-col gap-4">
  <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.projectsGroups.heading")}</h2>
  {#if actionError}
    <Notice class="px-1 text-[0.8rem]" message={actionError} onDismiss={() => { actionError = null; }} />
  {/if}
  {#if !projects.loaded}
    {#if projects.loading}<Loading layout="rows" rows={2} label={t("projects.loading")} />{/if}
  {:else if groups.length === 0}
    <p class="px-1 text-[0.8rem] text-muted-foreground">{t("settings.projectsGroups.empty")}</p>
  {:else}
    <ul class="flex flex-col gap-3">
      {#each groups as group (group.id)}
        {@const count = projectCount(group)}
        <li class="flex items-center justify-between gap-4 px-1 py-1">
          <ProjectPicturePicker
            name={group.name}
            color={group.color ?? null}
            image={group.image}
            icon={group.icon}
            label={t("projects.picture.edit", group.name)}
            size={32}
            saving={pendingGroupIds.has(group.id)}
            onChange={(picture) => void savePicture(group, picture)}
            onError={(message) => { actionError = message; }}
          />
          <div class="min-w-0 flex-1">
            {#if renamingGroupId === group.id}
              <input
                bind:this={nameInput}
                bind:value={nameDraft}
                class="field w-full px-2 py-1 text-[0.866667rem] text-foreground"
                aria-label={t("projects.navigator.groupNamePlaceholder")}
                placeholder={t("projects.navigator.groupNamePlaceholder")}
                onkeydown={(event) => handleNameKeydown(event, group)}
                onblur={() => void commitRename(group)}
              />
            {:else}
              <div class="truncate text-[0.866667rem] text-foreground">{group.name}</div>
              <div class="mt-0.5 truncate text-[0.8rem] text-muted-foreground">
                {t("settings.projectsGroups.projectCount", count)}
              </div>
            {/if}
          </div>
          {#if renamingGroupId !== group.id}
            <div class="flex shrink-0 items-center gap-2">
              <button
                type="button"
                class="inline-flex h-(--control-height) items-center justify-center rounded-md border border-border bg-card px-2.5 text-[0.8rem] font-medium text-foreground transition-colors hover:bg-accent disabled:cursor-wait disabled:opacity-50 dark:bg-transparent"
                disabled={pendingGroupIds.has(group.id)}
                aria-label={t("settings.projectsGroups.renameGroup", group.name)}
                onclick={() => beginRename(group)}
              >
                {t("projects.sidebar.rename")}
              </button>
              <button
                type="button"
                class="inline-flex h-(--control-height) items-center justify-center rounded-md border border-border bg-card px-2.5 text-[0.8rem] font-medium text-destructive transition-colors hover:bg-accent disabled:cursor-wait disabled:opacity-50 dark:bg-transparent"
                disabled={pendingGroupIds.has(group.id)}
                aria-label={t("projects.navigator.deleteGroup", group.name)}
                onclick={() => { deleteCandidate = group; }}
              >
                {t("common.delete")}
              </button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

{#if deleteCandidate}
  <ConfirmDialog
    title={t("projects.navigator.deleteGroupTitle", deleteCandidate.name)}
    message={t("projects.navigator.deleteGroupMessage", deleteCandidate.name, projectCount(deleteCandidate))}
    confirmLabel={t("projects.navigator.deleteGroupConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void confirmDelete()}
    onCancel={() => { deleteCandidate = null; }}
  />
{/if}
