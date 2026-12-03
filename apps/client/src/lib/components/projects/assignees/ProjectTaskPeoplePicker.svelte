<!--
  @component
  Who a task is assigned to or reviewed by, on a task detail row, a list cell, or a board card: an avatar stack that
  opens a picker of the people with access to the task's project, a floating menu on desktop and a bottom sheet on
  phones. Both roles follow the same rules: only active members can be added, a former member stays listed until taken
  off, and the picker says in one sentence why it cannot change anything when that is so.
-->
<script lang="ts">
  import { tick } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import UserRound from "@lucide/svelte/icons/user-round";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { formatList, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import {
    assigneeChangeFor,
    assigneeFailureReason,
    assigneePeople,
    assigneeStack,
    assigneeToggle,
    assigneeTrigger,
    formerAssignees,
    IDLE_ASSIGNEE_CHANGE,
    settleAssigneeChange,
    type AssignablePerson,
    type AssigneeAction,
    type AssigneeChange,
    type AssigneeEntry,
  } from "$lib/projects/assignees";
  import type { ProjectTaskPersonRole } from "$lib/projects/types";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  let {
    projectId,
    taskId,
    role,
    appearance = "property",
    disabled = false,
  }: {
    projectId: string;
    /** Null for a task draft, which can take people once it exists. */
    taskId: string | null;
    /** Whether the picker names who the task is assigned to or who reviews it. */
    role: ProjectTaskPersonRole;
    /** `property` is a task detail row, `cell` fills a list cell, and `card` sits on a board card. */
    appearance?: "property" | "cell" | "card";
    disabled?: boolean;
  } = $props();

  const PROPERTY_AVATAR_SIZE = 18;
  const CELL_AVATAR_SIZE = 20;
  const CARD_AVATAR_SIZE = 18;
  const MENU_AVATAR_SIZE = 20;

  const localization = getLocalization();
  const { t } = localization;
  const projects = useProjects();
  const people = getProjectPeople();
  const mobileLayout = BUILD_PLATFORM_PROFILE.shell === "mobile";

  let open = $state(false);
  let trigger = $state<HTMLButtonElement | null>(null);
  let panel = $state<HTMLDivElement | null>(null);
  let change = $state.raw<AssigneeChange>(IDLE_ASSIGNEE_CHANGE);
  let nextToken = 0;

  $effect(() => {
    people.ensure(projectId);
  });

  const peopleView = $derived(assigneePeople(people.read(projectId), people.ownPerson()));
  const roleText = $derived(
    role === "assignee"
      ? {
          label: t("projects.assignees.label"),
          none: t("projects.assignees.none"),
          noneLabel: t("projects.assignees.noneLabel"),
          changeFailed: t("projects.assignees.changeFailed"),
          notAllowed: t("projects.assignees.notAssignable"),
          loadingPeople: t("projects.assignees.loadingAssignees"),
          peopleFailed: t("projects.assignees.assigneesFailed"),
          noEditAccess: t("projects.assignees.noEditAccess"),
          noIdentity: t("projects.assignees.noIdentity"),
          saveFirst: t("projects.assignees.saveFirst"),
        }
      : {
          label: t("projects.reviewers.label"),
          none: t("projects.reviewers.none"),
          noneLabel: t("projects.reviewers.noneLabel"),
          changeFailed: t("projects.reviewers.changeFailed"),
          notAllowed: t("projects.reviewers.notReviewable"),
          loadingPeople: t("projects.reviewers.loadingReviewers"),
          peopleFailed: t("projects.reviewers.reviewersFailed"),
          noEditAccess: t("projects.reviewers.noEditAccess"),
          noIdentity: t("projects.reviewers.noIdentity"),
          saveFirst: t("projects.reviewers.saveFirst"),
        },
  );
  const holders = $derived(taskId === null ? [] : role === "assignee" ? projects.taskAssigneesForTask(taskId) : projects.taskReviewersForTask(taskId));
  const candidates = $derived(peopleView.phase === "ready" ? peopleView.candidates : null);
  const triggerView = $derived(assigneeTrigger(peopleView, holders));
  const entries = $derived<AssigneeEntry[]>(triggerView.phase === "ready" ? triggerView.entries : []);
  const unreadCount = $derived(triggerView.phase === "ready" ? 0 : triggerView.count);
  const former = $derived(formerAssignees(entries));
  const stack = $derived(assigneeStack(entries));
  const unreadStack = $derived(assigneeStack(Array.from({ length: unreadCount }, (_, index) => index)));
  const taskChange = $derived(assigneeChangeFor(change, taskId));
  const holderIds = $derived(new Set(holders.map((holder) => holder.personId)));
  const blockMessage = $derived.by(() => {
    if (taskId === null) return roleText.saveFirst;
    if (candidates?.block === "no_edit_access") return roleText.noEditAccess;
    if (candidates?.block === "no_identity") return roleText.noIdentity;
    return null;
  });
  const avatarSize = $derived(appearance === "cell" ? CELL_AVATAR_SIZE : appearance === "card" ? CARD_AVATAR_SIZE : PROPERTY_AVATAR_SIZE);
  const triggerName = $derived(entries.length === 1 ? entryName(entries[0]) : null);
  const triggerLabel = $derived.by(() => {
    if (unreadCount > 0) {
      return triggerView.phase === "failed" ? roleText.peopleFailed : roleText.loadingPeople;
    }
    if (entries.length === 0) return roleText.noneLabel;
    return holdersLabel(formatList(localization.locale, entries.map(entryName)));
  });

  function personName(person: AssignablePerson): string {
    if (person.isSelf) return t("contacts.you");
    return person.name ?? t("collaboration.share.unknownPerson");
  }

  function entryName(entry: AssigneeEntry): string {
    return entry.person === null ? t("projects.assignees.formerPerson") : personName(entry.person);
  }

  /** Names everyone holding the role on the task, as the trigger's accessible label. */
  function holdersLabel(names: string): string {
    return role === "assignee" ? t("projects.assignees.assignedTo", names) : t("projects.reviewers.reviewedBy", names);
  }

  /** Saves one change of the picker's role on task `target`. */
  function writePerson(target: string, personId: string, action: AssigneeAction): Promise<void> {
    if (role === "assignee") {
      return action === "assign" ? projects.assignTaskPerson(target, personId) : projects.unassignTaskPerson(target, personId);
    }
    return action === "assign" ? projects.addTaskReviewer(target, personId) : projects.removeTaskReviewer(target, personId);
  }

  async function openPicker(): Promise<void> {
    open = true;
    await tick();
    (panel?.querySelector<HTMLElement>("[data-assignee-row]:not(:disabled), [data-assignee-focus]") ?? panel)?.focus();
  }

  function closePicker(restoreFocus = true): void {
    open = false;
    if (restoreFocus) trigger?.focus();
  }

  function togglePicker(): void {
    if (open) closePicker();
    else void openPicker();
  }

  /** Runs one change of the role; resolves whether it landed, for the failure notice's retry feedback. */
  async function run(personId: string, action: AssigneeAction): Promise<boolean> {
    if (taskId === null) return false;
    const target = taskId;
    const token = ++nextToken;
    change = { phase: "saving", taskId: target, personId, action, token };
    try {
      await writePerson(target, personId, action);
      change = settleAssigneeChange(change, token, null);
      return true;
    } catch (error: unknown) {
      console.error(`Change task ${role} people failed`, error);
      change = settleAssigneeChange(change, token, assigneeFailureReason(error));
      return false;
    }
  }

  function toggle(personId: string): void {
    if (taskChange.phase === "saving") return;
    void run(personId, assigneeToggle(holders, personId));
  }

  function retry(): Promise<boolean> {
    if (taskChange.phase !== "failed") return Promise.resolve(false);
    return run(taskChange.personId, taskChange.action);
  }

  /** Whether nothing in the picker can change; a running change only holds the rows, so focus stays where it is. */
  function rowsBlocked(): boolean {
    return disabled || blockMessage !== null;
  }

  function handlePanelKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.stopPropagation();
      closePicker();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const rows = [...(panel?.querySelectorAll<HTMLButtonElement>("[data-assignee-row]:not(:disabled)") ?? [])];
    if (rows.length === 0) return;
    event.preventDefault();
    const index = rows.findIndex((row) => row === document.activeElement);
    const step = event.key === "ArrowDown" ? 1 : -1;
    rows[(index + step + rows.length) % rows.length]?.focus();
  }
</script>

{#snippet avatar(entry: AssigneeEntry, size: number)}
  {#if entry.person === null}
    <span class="grid shrink-0 place-items-center rounded-[22%] bg-muted text-muted-foreground" style={`width:${size}px;height:${size}px`} aria-hidden="true">
      <UserRound size={Math.round(size * 0.65)} strokeWidth={1.75} />
    </span>
  {:else}
    <SharePersonAvatar personKey={entry.person.personKey} name={personName(entry.person)} hue={entry.person.hue} isSelf={entry.person.isSelf} {size} />
  {/if}
{/snippet}

{#snippet stackView(size: number)}
  <span class="flex shrink-0 items-center -space-x-1">
    {#each stack.shown as entry (entry.personId)}
      <span class="rounded-[22%] ring-2 ring-background">{@render avatar(entry, size)}</span>
    {/each}
    {#if stack.more > 0}
      <span
        class="relative grid min-w-5 place-items-center rounded-full bg-muted px-1 text-[0.666667rem] text-muted-foreground ring-2 ring-background"
        style={`height:${size}px`}
        aria-hidden="true"
      >{t("projects.assignees.more", formatNumber(localization.locale, stack.more))}</span>
    {/if}
  </span>
{/snippet}

{#snippet unreadStackView(size: number)}
  <span class="flex shrink-0 items-center -space-x-1" aria-hidden="true">
    {#each unreadStack.shown as index (index)}
      <span class="block rounded-[22%] bg-muted ring-2 ring-background" style={`width:${size}px;height:${size}px`}></span>
    {/each}
    {#if unreadStack.more > 0}
      <span class="relative grid min-w-5 place-items-center rounded-full bg-muted px-1 text-[0.666667rem] text-muted-foreground ring-2 ring-background" style={`height:${size}px`}>
        {t("projects.assignees.more", formatNumber(localization.locale, unreadStack.more))}
      </span>
    {/if}
  </span>
{/snippet}

{#snippet personRow(entry: AssigneeEntry, detail: string | null)}
  {@const checked = holderIds.has(entry.personId)}
  {@const saving = taskChange.phase === "saving" && taskChange.personId === entry.personId}
  <button
    type="button"
    role="menuitemcheckbox"
    aria-checked={checked}
    class="menu-item"
    disabled={rowsBlocked()}
    aria-disabled={taskChange.phase === "saving"}
    aria-busy={saving}
    data-assignee-row={entry.personId}
    onclick={() => toggle(entry.personId)}
  >
    {@render avatar(entry, MENU_AVATAR_SIZE)}
    <span class="grid min-w-0 flex-1">
      <span class="truncate">{entryName(entry)}</span>
      {#if detail}<span class="truncate text-panel-detail text-muted-foreground">{detail}</span>{/if}
    </span>
    {#if saving}
      <Loading layout="inline" delay={0} />
    {:else if checked}
      <Check class="size-3.5 shrink-0" aria-hidden="true" />
    {/if}
  </button>
{/snippet}

{#snippet content()}
  {#if peopleView.phase === "loading"}
    <Loading layout="rows" rows={2} label={t("projects.assignees.loading")} />
  {:else if peopleView.phase === "failed"}
    <Notice
      message={peopleView.failure.source === "identity" ? t("projects.assignees.identityFailed") : t("projects.assignees.readFailed")}
      onRetry={() => people.reload(projectId)}
    />
  {:else}
    {#if blockMessage}
      <p class="px-2 py-1 text-panel-detail text-muted-foreground" tabindex="-1" data-assignee-focus>{blockMessage}</p>
    {/if}
    <div class="flex flex-col" role="menu" aria-label={roleText.label} tabindex="-1">
      {#each peopleView.candidates.people as person (person.personId)}
        {@render personRow({ personId: person.personId, person, assignable: true }, null)}
      {/each}
      {#if former.length > 0}
        <div role="separator" class="menu-separator"></div>
        {#each former as entry (entry.personId)}
          {@render personRow(entry, t("projects.assignees.former"))}
        {/each}
      {/if}
    </div>
    {#if taskChange.phase === "failed"}
      {#if taskChange.reason === "not_assignable"}
        <Notice class="mt-1" message={roleText.notAllowed} />
      {:else}
        <Notice class="mt-1" message={roleText.changeFailed} onRetry={retry} />
      {/if}
    {/if}
  {/if}
{/snippet}

<button
  bind:this={trigger}
  type="button"
  class={cn(
    appearance === "cell" && "absolute inset-0 z-0 flex cursor-pointer items-center px-2 disabled:cursor-not-allowed",
    appearance === "property" && "flex min-h-(--control-height) w-full min-w-0 items-center gap-1.5 rounded-md px-1.5 text-left text-[0.8rem] hover:bg-accent disabled:cursor-not-allowed",
    appearance === "card" && "flex shrink-0 items-center justify-center rounded-md px-1 text-muted-foreground hover:bg-accent disabled:cursor-not-allowed",
    appearance === "card" && (mobileLayout ? "min-h-11 min-w-11" : "min-h-6 min-w-6"),
    appearance !== "cell" && open && "bg-accent",
  )}
  {disabled}
  aria-label={triggerLabel}
  aria-haspopup="dialog"
  aria-expanded={open}
  data-app-tooltip={appearance === "card" || (appearance === "cell" && (entries.length > 0 || unreadCount > 0)) ? triggerLabel : undefined}
  data-collection-cell-primary={appearance === "cell" ? true : undefined}
  data-task-people={role}
  onclick={togglePicker}
>
  {#if triggerView.phase === "failed" && unreadCount > 0}
    <CircleAlert class="size-3.5 shrink-0 text-destructive" aria-hidden="true" />
    {#if appearance === "property"}
      <span class="min-w-0 truncate text-muted-foreground">{roleText.peopleFailed}</span>
    {/if}
  {:else if unreadCount > 0}
    {@render unreadStackView(avatarSize)}
  {:else if entries.length > 0}
    {@render stackView(avatarSize)}
    {#if appearance === "property" && triggerName}
      <span class="min-w-0 truncate">{triggerName}</span>
    {/if}
  {:else if appearance === "property"}
    <span class="min-w-0 truncate text-muted-foreground">{roleText.none}</span>
  {:else if appearance === "card"}
    <UserRound class="size-3.5 shrink-0" aria-hidden="true" />
  {/if}
</button>

{#if open}
  {#if mobileLayout}
    <BottomSheet label={roleText.label} onClose={() => closePicker()} onKeydown={handlePanelKeydown}>
      <div bind:this={panel} class="surface-floating-body flex min-h-0 flex-col overflow-y-auto outline-none" tabindex="-1" use:scrollEdgeFadeAction>
        {@render content()}
      </div>
    </BottomSheet>
  {:else}
    <div
      bind:this={panel}
      use:portal
      use:anchoredPopover={{ anchor: trigger ?? undefined, onOutside: () => closePicker(false) }}
      class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden outline-none"
      role="dialog"
      aria-label={roleText.label}
      tabindex="-1"
      data-app-floating-surface
      onkeydown={handlePanelKeydown}
    >
      <div class="surface-floating-body flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden" use:scrollEdgeFadeAction>
        {@render content()}
      </div>
    </div>
  {/if}
{/if}
