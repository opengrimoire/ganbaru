<!--
  @component
  The people a task names, on a task detail row, a list cell, or a board card: an avatar stack that opens a picker of
  the people with access to the task's project and the Chat agents it can use, a floating menu on desktop and a bottom
  sheet on phones. It edits a built-in role (assignees or reviewers) or a person custom field. Every target follows the
  same rules: only active members and the agents the project can use can be added, a former member or an agent that is
  no longer available stays listed until taken off, and the picker says in one sentence why it cannot change anything
  when that is so. A person field also lists people outside the project by name, which can be added and removed there.
-->
<script lang="ts">
  import { tick } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import UserRound from "@lucide/svelte/icons/user-round";
  import X from "@lucide/svelte/icons/x";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import AvatarCountTile from "$lib/components/profile/AvatarCountTile.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import type { ChatParticipantRead } from "$lib/chat/contracts";
  import { loadChatParticipantAvatar, type ChatParticipantAvatarComponent } from "./agent-avatar-loader";
  import type { EventColor } from "$lib/calendar/types";
  import { formatList, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import {
    applyPeopleEdit,
    assigneeChangeFor,
    assigneeFailureReason,
    assigneePeople,
    assigneeStack,
    assigneeToggle,
    assigneeTrigger,
    formerAssignees,
    IDLE_ASSIGNEE_CHANGE,
    PERSON_FIELD_NAME_MAX_CHARS,
    peopleEditTouchesMember,
    personFieldMembers,
    personFieldOutsideNames,
    personFieldValueUpdate,
    settleAssigneeChange,
    type AssignablePerson,
    type AssigneeChange,
    type AssigneeEntry,
    type PeopleEdit,
    type PeopleTarget,
    type PersonHolder,
  } from "$lib/projects/assignees";
  import type { ProjectTaskAgent } from "$lib/projects/types";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  let {
    projectId,
    taskId,
    target,
    appearance = "property",
    disabled = false,
  }: {
    projectId: string;
    /** Null for a task draft, which can take people once it exists. */
    taskId: string | null;
    /** The role or person field the picker names people for. */
    target: PeopleTarget;
    /** `property` is a task detail row, `cell` fills a list cell, and `card` sits on a board card. */
    appearance?: "property" | "cell" | "card";
    disabled?: boolean;
  } = $props();

  const PROPERTY_AVATAR_SIZE = 18;
  const CELL_AVATAR_SIZE = 20;
  const CARD_AVATAR_SIZE = 18;
  const MENU_AVATAR_SIZE = 20;
  /** Palette slot the avatar of a person outside the project draws from. */
  const OUTSIDE_AVATAR_COLOR: EventColor = 0;

  /** One avatar of the trigger stack: a member read from the project's people, one not read yet, or an outside name. */
  type StackItem =
    | { key: string; kind: "member"; entry: AssigneeEntry }
    | { key: string; kind: "unread" }
    | { key: string; kind: "outside"; name: string };

  const localization = getLocalization();
  const { t } = localization;
  const projects = useProjects();
  const people = getProjectPeople();
  const mobileLayout = BUILD_PLATFORM_PROFILE.shell === "mobile";

  let open = $state(false);
  let trigger = $state<HTMLButtonElement | null>(null);
  let panel = $state<HTMLDivElement | null>(null);
  let change = $state.raw<AssigneeChange>(IDLE_ASSIGNEE_CHANGE);
  let outsideDraft = $state("");
  let nextToken = 0;

  /** The Chat avatar agents draw once it loads; until then, or if it fails, an agent shows its initial. */
  let agentAvatar = $state.raw<ChatParticipantAvatarComponent | null>(null);

  $effect(() => {
    people.ensureAgents(projectId);
  });

  $effect(() => {
    if (agentAvatar !== null || !showsAgents) return;
    loadChatParticipantAvatar().then(
      (component) => {
        agentAvatar = component;
      },
      (error: unknown) => {
        console.error("load Chat participant avatar failed", error);
      },
    );
  });

  const peopleView = $derived(assigneePeople(people.read(projectId), people.ownPerson(), people.agents(projectId)));
  const targetText = $derived.by(() => {
    if (target.kind === "field") {
      return {
        label: target.field.name,
        none: t("projects.customFields.personNone"),
        noneLabel: t("projects.customFields.personNoneLabel", target.field.name),
        changeFailed: t("projects.customFields.valueSaveFailed"),
        notAllowed: t("projects.customFields.personNotAssignable"),
        loadingPeople: t("projects.customFields.personLoading", target.field.name),
        peopleFailed: t("projects.customFields.personFailed", target.field.name),
        noEditAccess: t("projects.customFields.personNoEditAccess"),
        noIdentity: t("projects.customFields.personNoIdentity"),
        saveFirst: t("projects.customFields.personSaveFirst"),
      };
    }
    return target.role === "assignee"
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
        };
  });
  const fieldEntries = $derived(
    target.kind === "field" && taskId !== null ? (projects.customFieldValueForTask(taskId, target.field.id)?.personEntries ?? []) : [],
  );
  const holders = $derived<PersonHolder[]>(
    taskId === null ? [] : target.kind === "role" ? projects.taskPeopleForTask(taskId, target.role) : personFieldMembers(fieldEntries),
  );
  const outsideNames = $derived(personFieldOutsideNames(fieldEntries));
  const candidates = $derived(peopleView.phase === "ready" ? peopleView.candidates : null);
  const triggerView = $derived(assigneeTrigger(peopleView, holders));
  const entries = $derived<AssigneeEntry[]>(triggerView.phase === "ready" ? triggerView.entries : []);
  const unreadCount = $derived(triggerView.phase === "ready" ? 0 : triggerView.count);
  const former = $derived(formerAssignees(entries));
  const formerPeople = $derived(former.filter((entry) => entry.kind === "person"));
  const formerAgents = $derived(former.filter((entry) => entry.kind === "agent"));
  const offeredAgents = $derived(candidates?.agents.filter((agent) => agent.assignable) ?? []);
  const showsAgents = $derived(entries.some((entry) => entry.kind === "agent") || (open && offeredAgents.length > 0));
  const stackItems = $derived<StackItem[]>([
    ...entries.map((entry): StackItem => ({ key: `${entry.kind}:${entry.participantId}`, kind: "member", entry })),
    ...Array.from({ length: unreadCount }, (_, index): StackItem => ({ key: `unread:${index}`, kind: "unread" })),
    ...outsideNames.map((name): StackItem => ({ key: `outside:${name}`, kind: "outside", name })),
  ]);
  const stack = $derived(assigneeStack(stackItems));
  const taskChange = $derived(assigneeChangeFor(change, taskId));
  const holderIds = $derived(new Set(holders.map((holder) => holder.participantId)));
  const blockMessage = $derived.by(() => {
    if (taskId === null) return targetText.saveFirst;
    if (candidates?.block === "no_edit_access") return targetText.noEditAccess;
    if (candidates?.block === "no_identity") return targetText.noIdentity;
    return null;
  });
  /** Agents and outside names need no identity, only a saved task and the right to edit it. */
  const outsideBlocked = $derived(disabled || taskId === null || candidates?.block === "no_edit_access");
  const avatarSize = $derived(appearance === "cell" ? CELL_AVATAR_SIZE : appearance === "card" ? CARD_AVATAR_SIZE : PROPERTY_AVATAR_SIZE);
  const triggerName = $derived(unreadCount === 0 && stackItems.length === 1 ? stackItemName(stackItems[0]) : null);
  const triggerLabel = $derived.by(() => {
    if (unreadCount > 0) {
      return triggerView.phase === "failed" ? targetText.peopleFailed : targetText.loadingPeople;
    }
    if (stackItems.length === 0) return targetText.noneLabel;
    return holdersLabel(formatList(localization.locale, stackItems.map(stackItemName)));
  });

  function personName(person: AssignablePerson): string {
    if (person.isSelf) return t("contacts.you");
    return person.name ?? t("collaboration.share.unknownPerson");
  }

  function entryName(entry: AssigneeEntry): string {
    if (entry.kind === "agent") return entry.agent?.name ?? t("projects.assignees.removedAgent");
    return entry.person === null ? t("projects.assignees.formerPerson") : personName(entry.person);
  }

  /** The Chat participant an agent entry's avatar draws, which resolves its model icon from the Chat agents. */
  function agentParticipant(entry: AssigneeEntry & { kind: "agent" }): ChatParticipantRead {
    return {
      id: entry.participantId,
      kind: "ai_agent",
      displayName: entryName(entry),
      avatar: { schemaVersion: 1, value: {} },
      revision: 0,
      archivedAt: null,
    };
  }

  /** The entry an offered agent's picker row stands for. */
  function agentEntry(agent: ProjectTaskAgent): AssigneeEntry {
    return { kind: "agent", participantId: agent.participantId, agent, assignable: agent.assignable };
  }

  function stackItemName(item: StackItem): string {
    if (item.kind === "member") return entryName(item.entry);
    if (item.kind === "outside") return item.name;
    return "";
  }

  /** Names everyone the target lists on the task, as the trigger's accessible label. */
  function holdersLabel(names: string): string {
    if (target.kind === "field") return t("projects.customFields.personHolders", target.field.name, names);
    return target.role === "assignee" ? t("projects.assignees.assignedTo", names) : t("projects.reviewers.reviewedBy", names);
  }

  /** Saves one people change on task `task`; a person field reads its latest entries so concurrent edits are kept. */
  function writeEdit(task: string, edit: PeopleEdit): Promise<void> {
    if (target.kind === "field") {
      const current = projects.customFieldValueForTask(task, target.field.id)?.personEntries ?? [];
      return projects.saveCustomFieldValue(personFieldValueUpdate(task, target.field.id, applyPeopleEdit(current, edit)));
    }
    if (edit.kind === "outside") return Promise.resolve();
    const participantId = edit.kind === "member" ? edit.personId : edit.agentId;
    return edit.action === "assign"
      ? projects.addTaskPerson(task, target.role, participantId)
      : projects.removeTaskPerson(task, target.role, participantId);
  }

  async function openPicker(): Promise<void> {
    people.refreshAgents(projectId);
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

  /** Runs one people change; resolves whether it landed, for the failure notice's retry feedback. */
  async function run(edit: PeopleEdit): Promise<boolean> {
    if (taskId === null) return false;
    const task = taskId;
    const token = ++nextToken;
    change = { phase: "saving", taskId: task, edit, token };
    try {
      await writeEdit(task, edit);
      change = settleAssigneeChange(change, token, null);
      return true;
    } catch (error: unknown) {
      console.error(`Change task people (${target.kind}) failed`, error);
      change = settleAssigneeChange(change, token, assigneeFailureReason(error));
      return false;
    }
  }

  function toggle(entry: AssigneeEntry): void {
    if (taskChange.phase === "saving") return;
    const action = assigneeToggle(holders, entry.participantId);
    void run(entry.kind === "agent" ? { kind: "agent", agentId: entry.participantId, action } : { kind: "member", personId: entry.participantId, action });
  }

  function removeOutside(name: string): void {
    if (taskChange.phase === "saving") return;
    void run({ kind: "outside", name, action: "unassign" });
  }

  async function addOutside(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const name = outsideDraft.trim();
    if (!name || taskChange.phase === "saving") return;
    if (await run({ kind: "outside", name, action: "assign" })) outsideDraft = "";
  }

  function retry(): Promise<boolean> {
    if (taskChange.phase !== "failed") return Promise.resolve(false);
    return run(taskChange.edit);
  }

  /**
   * Whether an entry of `kind` cannot change; a running change only holds the rows, so focus stays where it is. Agents
   * need no person identity, so only a missing edit right holds them.
   */
  function rowsBlocked(kind: AssigneeEntry["kind"]): boolean {
    if (kind === "agent") return outsideBlocked;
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
  {#if entry.kind === "agent"}
    {#if agentAvatar}
      {@const AgentAvatar = agentAvatar}
      <AgentAvatar participant={agentParticipant(entry)} {size} />
    {:else}
      <span class="grid shrink-0 place-items-center rounded-[22%] bg-muted text-muted-foreground" style={`width:${size}px;height:${size}px`} aria-hidden="true">
        {entryName(entry).slice(0, 1).toLocaleUpperCase()}
      </span>
    {/if}
  {:else if entry.person === null}
    <span class="grid shrink-0 place-items-center rounded-[22%] bg-muted text-muted-foreground" style={`width:${size}px;height:${size}px`} aria-hidden="true">
      <UserRound size={Math.round(size * 0.65)} strokeWidth={1.75} />
    </span>
  {:else}
    <SharePersonAvatar personKey={entry.person.personKey} name={personName(entry.person)} hue={entry.person.hue} isSelf={entry.person.isSelf} {size} />
  {/if}
{/snippet}

{#snippet stackView(size: number)}
  <span class="flex shrink-0 items-center gap-0.5" aria-hidden={unreadCount > 0 ? "true" : undefined}>
    {#each stack.shown as item (item.key)}
      {#if item.kind === "member"}
        {@render avatar(item.entry, size)}
      {:else if item.kind === "outside"}
        <PersonAvatar displayName={item.name} color={OUTSIDE_AVATAR_COLOR} {size} />
      {:else}
        <span class="block shrink-0 rounded-[22%] bg-muted" style={`width:${size}px;height:${size}px`}></span>
      {/if}
    {/each}
    {#if stack.more > 0}
      <AvatarCountTile label={t("projects.assignees.more", formatNumber(localization.locale, stack.more))} {size} />
    {/if}
  </span>
{/snippet}

{#snippet personRow(entry: AssigneeEntry, detail: string | null)}
  {@const checked = holderIds.has(entry.participantId)}
  {@const saving = taskChange.phase === "saving" && peopleEditTouchesMember(taskChange.edit, entry.participantId)}
  <button
    type="button"
    role="menuitemcheckbox"
    aria-checked={checked}
    class="menu-item"
    disabled={rowsBlocked(entry.kind)}
    aria-disabled={taskChange.phase === "saving"}
    aria-busy={saving}
    data-assignee-row={entry.participantId}
    onclick={() => toggle(entry)}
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

{#snippet outsideSection()}
  {#if outsideNames.length > 0}
    <div class="flex flex-col" role="menu" aria-label={t("projects.customFields.outsidePeople")} tabindex="-1">
      {#each outsideNames as name (name)}
        {@const saving = taskChange.phase === "saving" && taskChange.edit.kind === "outside" && taskChange.edit.name === name}
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          disabled={outsideBlocked}
          aria-disabled={taskChange.phase === "saving"}
          aria-busy={saving}
          aria-label={t("projects.customFields.removeOutsidePerson", name)}
          data-assignee-row={`outside:${name}`}
          onclick={() => removeOutside(name)}
        >
          <PersonAvatar displayName={name} color={OUTSIDE_AVATAR_COLOR} size={MENU_AVATAR_SIZE} />
          <span class="grid min-w-0 flex-1">
            <span class="truncate">{name}</span>
            <span class="truncate text-panel-detail text-muted-foreground">{t("projects.customFields.outsidePerson")}</span>
          </span>
          {#if saving}
            <Loading layout="inline" delay={0} />
          {:else}
            <X class="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
          {/if}
        </button>
      {/each}
    </div>
  {/if}
  <form class="px-1 pt-1" onsubmit={(event) => { void addOutside(event); }}>
    <input
      class="field w-full text-[0.8rem]"
      bind:value={outsideDraft}
      maxlength={PERSON_FIELD_NAME_MAX_CHARS}
      aria-label={t("projects.customFields.addOutsidePerson")}
      placeholder={t("projects.customFields.addOutsidePerson")}
      disabled={outsideBlocked}
    />
  </form>
{/snippet}

{#snippet content()}
  {#if peopleView.phase === "loading"}
    <Loading layout="rows" rows={2} label={t("projects.assignees.loading")} />
  {:else if peopleView.phase === "failed"}
    <Notice
      message={peopleView.failure.source === "identity" ? t("projects.assignees.identityFailed") : peopleView.failure.source === "agents" ? t("projects.assignees.agentsFailed") : t("projects.assignees.readFailed")}
      onRetry={() => people.reload(projectId)}
    />
  {:else}
    {#if blockMessage}
      <p class="px-2 py-1 text-panel-detail text-muted-foreground" tabindex="-1" data-assignee-focus>{blockMessage}</p>
    {/if}
    <div class="flex flex-col" role="menu" aria-label={targetText.label} tabindex="-1">
      {#each peopleView.candidates.people as person (person.personId)}
        {@render personRow({ kind: "person", participantId: person.personId, person, assignable: true }, null)}
      {/each}
      {#if formerPeople.length > 0}
        <div role="separator" class="menu-separator"></div>
        {#each formerPeople as entry (entry.participantId)}
          {@render personRow(entry, t("projects.assignees.former"))}
        {/each}
      {/if}
      {#if offeredAgents.length > 0 || formerAgents.length > 0}
        <div role="separator" class="menu-separator"></div>
        <div class="menu-label" role="presentation">{t("projects.assignees.agents")}</div>
        {#each offeredAgents as agent (agent.participantId)}
          {@render personRow(agentEntry(agent), null)}
        {/each}
        {#each formerAgents as entry (entry.participantId)}
          {@render personRow(entry, t("projects.assignees.agentUnavailable"))}
        {/each}
      {/if}
    </div>
  {/if}
  {#if target.kind === "field"}
    <div role="separator" class="menu-separator"></div>
    {@render outsideSection()}
  {/if}
  {#if taskChange.phase === "failed"}
    {#if taskChange.reason === "not_assignable"}
      <Notice class="mt-1" message={targetText.notAllowed} />
    {:else}
      <Notice class="mt-1" message={targetText.changeFailed} onRetry={retry} />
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
  data-app-tooltip={appearance === "card" || (appearance === "cell" && stackItems.length > 0) ? triggerLabel : undefined}
  data-collection-cell-primary={appearance === "cell" ? true : undefined}
  data-task-people={target.kind === "role" ? target.role : "field"}
  onclick={togglePicker}
>
  {#if triggerView.phase === "failed" && unreadCount > 0}
    <CircleAlert class="size-3.5 shrink-0 text-destructive" aria-hidden="true" />
    {#if appearance === "property"}
      <span class="min-w-0 truncate text-muted-foreground">{targetText.peopleFailed}</span>
    {/if}
  {:else if stackItems.length > 0}
    {@render stackView(avatarSize)}
    {#if appearance === "property" && triggerName}
      <span class="min-w-0 truncate">{triggerName}</span>
    {/if}
  {:else if appearance === "property"}
    <span class="min-w-0 truncate text-muted-foreground">{targetText.none}</span>
  {:else if appearance === "card"}
    <UserRound class="size-3.5 shrink-0" aria-hidden="true" />
  {/if}
</button>

{#if open}
  {#if mobileLayout}
    <BottomSheet label={targetText.label} onClose={() => closePicker()} onKeydown={handlePanelKeydown}>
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
      aria-label={targetText.label}
      tabindex="-1"
      data-app-floating-surface
      onkeydown={handlePanelKeydown}
    >
      <div class="surface-floating-body flex min-h-0 flex-col overflow-y-auto overflow-x-hidden" use:scrollEdgeFadeAction>
        {@render content()}
      </div>
    </div>
  {/if}
{/if}
