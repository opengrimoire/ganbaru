<!--
  @component
  Who a task is assigned to: an avatar stack that opens a picker of the people with access to the task's project, a
  floating menu on desktop and a bottom sheet on phones. Only active members can be added, a former member stays
  listed until taken off, and the picker says in one sentence why it cannot change anything when that is so.
-->
<script lang="ts">
  import { tick } from "svelte";
  import Check from "@lucide/svelte/icons/check";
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
    assigneeEntries,
    assigneePeople,
    assigneeStack,
    assigneeToggle,
    formerAssignees,
    IDLE_ASSIGNEE_CHANGE,
    settleAssigneeChange,
    type AssignablePerson,
    type AssigneeAction,
    type AssigneeChange,
    type AssigneeEntry,
  } from "$lib/projects/assignees";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  let {
    projectId,
    taskId,
    appearance = "property",
    disabled = false,
  }: {
    projectId: string;
    /** Null for a task draft, which can take assignees once it exists. */
    taskId: string | null;
    /** `property` is a task detail row; `cell` fills a list cell. */
    appearance?: "property" | "cell";
    disabled?: boolean;
  } = $props();

  const PROPERTY_AVATAR_SIZE = 18;
  const CELL_AVATAR_SIZE = 20;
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
  const assignees = $derived(taskId === null ? [] : projects.taskAssigneesForTask(taskId));
  const candidates = $derived(peopleView.phase === "ready" ? peopleView.candidates : null);
  const entries = $derived<AssigneeEntry[]>(
    candidates === null
      ? assignees.map((assignee) => ({ personId: assignee.personId, person: null, assignable: false }))
      : assigneeEntries(assignees, candidates),
  );
  const former = $derived(candidates === null ? [] : formerAssignees(entries));
  const stack = $derived(assigneeStack(entries));
  const taskChange = $derived(assigneeChangeFor(change, taskId));
  const assignedIds = $derived(new Set(assignees.map((assignee) => assignee.personId)));
  const blockMessage = $derived.by(() => {
    if (taskId === null) return t("projects.assignees.saveFirst");
    if (candidates?.block === "no_edit_access") return t("projects.assignees.noEditAccess");
    if (candidates?.block === "no_identity") return t("projects.assignees.noIdentity");
    return null;
  });
  const avatarSize = $derived(appearance === "cell" ? CELL_AVATAR_SIZE : PROPERTY_AVATAR_SIZE);
  const triggerName = $derived(entries.length === 1 ? entryName(entries[0]) : null);
  const triggerLabel = $derived(
    entries.length === 0
      ? t("projects.assignees.noneLabel")
      : t("projects.assignees.assignedTo", formatList(localization.locale, entries.map(entryName))),
  );

  function personName(person: AssignablePerson): string {
    if (person.isSelf) return t("contacts.you");
    return person.name ?? t("collaboration.share.unknownPerson");
  }

  function entryName(entry: AssigneeEntry): string {
    return entry.person === null ? t("projects.assignees.formerPerson") : personName(entry.person);
  }

  async function openPicker(): Promise<void> {
    open = true;
    await tick();
    panel?.querySelector<HTMLElement>("[data-assignee-row]:not(:disabled), [data-assignee-focus]")?.focus();
  }

  function closePicker(restoreFocus = true): void {
    open = false;
    if (restoreFocus) trigger?.focus();
  }

  function togglePicker(): void {
    if (open) closePicker();
    else void openPicker();
  }

  /** Runs one assignee change; resolves whether it landed, for the failure notice's retry feedback. */
  async function run(personId: string, action: AssigneeAction): Promise<boolean> {
    if (taskId === null) return false;
    const target = taskId;
    const token = ++nextToken;
    change = { phase: "saving", taskId: target, personId, action, token };
    try {
      if (action === "assign") await projects.assignTaskPerson(target, personId);
      else await projects.unassignTaskPerson(target, personId);
      change = settleAssigneeChange(change, token, true);
      return true;
    } catch (error: unknown) {
      console.error("Change task assignees failed", error);
      change = settleAssigneeChange(change, token, false);
      return false;
    }
  }

  function toggle(personId: string): void {
    if (taskChange.phase === "saving") return;
    void run(personId, assigneeToggle(assignees, personId));
  }

  function retry(): Promise<boolean> {
    if (taskChange.phase !== "failed") return Promise.resolve(false);
    return run(taskChange.personId, taskChange.action);
  }

  function rowsLocked(): boolean {
    return disabled || blockMessage !== null || taskChange.phase === "saving";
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

{#snippet personRow(entry: AssigneeEntry, detail: string | null)}
  {@const checked = assignedIds.has(entry.personId)}
  {@const saving = taskChange.phase === "saving" && taskChange.personId === entry.personId}
  <button
    type="button"
    role="menuitemcheckbox"
    aria-checked={checked}
    class="menu-item"
    disabled={rowsLocked()}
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
    <Notice message={t("projects.assignees.readFailed")} onRetry={() => people.reload(projectId)} />
  {:else}
    {#if blockMessage}
      <p class="px-2 py-1 text-panel-detail text-muted-foreground" tabindex="-1" data-assignee-focus>{blockMessage}</p>
    {/if}
    <div class="flex flex-col" role="menu" aria-label={t("projects.assignees.label")} tabindex="-1">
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
      <Notice class="mt-1" message={t("projects.assignees.changeFailed")} onRetry={retry} />
    {/if}
  {/if}
{/snippet}

<button
  bind:this={trigger}
  type="button"
  class={cn(
    appearance === "cell"
      ? "absolute inset-0 z-0 flex cursor-pointer items-center px-2 disabled:cursor-not-allowed"
      : "flex min-h-(--control-height) w-full min-w-0 items-center gap-1.5 rounded-md px-1.5 text-left text-[0.8rem] hover:bg-accent disabled:cursor-not-allowed",
    appearance === "property" && open && "bg-accent",
  )}
  {disabled}
  aria-label={triggerLabel}
  aria-haspopup={mobileLayout ? "dialog" : "menu"}
  aria-expanded={open}
  data-app-tooltip={appearance === "cell" && entries.length > 0 ? triggerLabel : undefined}
  data-collection-cell-primary={appearance === "cell" ? true : undefined}
  data-task-assignees
  onclick={togglePicker}
>
  {#if entries.length > 0}
    {@render stackView(avatarSize)}
    {#if appearance === "property" && triggerName}
      <span class="min-w-0 truncate">{triggerName}</span>
    {/if}
  {:else if appearance === "property"}
    <span class="min-w-0 truncate text-muted-foreground">{t("projects.assignees.none")}</span>
  {/if}
</button>

{#if open}
  {#if mobileLayout}
    <BottomSheet label={t("projects.assignees.label")} onClose={() => closePicker()} onKeydown={handlePanelKeydown}>
      <div bind:this={panel} class="surface-floating-body flex min-h-0 flex-col overflow-y-auto" use:scrollEdgeFadeAction>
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
      aria-label={t("projects.assignees.label")}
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
