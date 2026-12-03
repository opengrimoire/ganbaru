<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import Bot from "@lucide/svelte/icons/bot";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import X from "@lucide/svelte/icons/x";
  import { agentNeedsSetupHere } from "$lib/chat/agents/agent-setup";
  import type { ChatAiAgentRead } from "$lib/chat/contracts";
  import ChatParticipantAvatar from "$lib/components/chat/identity/ChatParticipantAvatar.svelte";
  import ProjectPickerMobileDialog from "$lib/components/projects/pickers/ProjectPickerMobileDialog.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import AddContactDialog from "./AddContactDialog.svelte";
  import { floatPanel } from "./float-panel";
  import {
    AGENT_PARTICIPANT,
    CONTACT_PARTICIPANT,
    PERSON_PARTICIPANT,
    participantGroup,
    pickerOffersOneKind,
    type ParticipantSelection,
    type PersonPickState,
    type PickablePeopleRead,
    type PickablePerson,
  } from "./model";
  import PersonAvatar from "./PersonAvatar.svelte";
  import PersonNameLines from "./PersonNameLines.svelte";

  /**
   * The one member picker: contacts, project people, and agents in one searchable list with multi-selection chips, the
   * way messaging apps build a group, or a single-choice list of people where choosing a row is the action. A picker of
   * one kind has no title or group labels, since its trigger says what it adds, and keeps a creation action as a quiet
   * entry after the list. Desktop anchors it to its trigger; the mobile shell shows it as a sheet.
   */
  let {
    anchor = null,
    title,
    agents = [],
    memberAgentIds = new Set<string>(),
    memberContactKeys = new Set<string>(),
    people = null,
    memberPersonKeys = new Set<string>(),
    includeContacts = true,
    includeAgents = false,
    mode = "multiple",
    maxSelected = null,
    hint = null,
    pick = { phase: "idle" },
    horizontalAlign = "end",
    confirmLabel = null,
    onConfirm,
    onPick,
    onClose,
    onNewAgent,
  }: {
    /** Trigger the desktop panel anchors to; the mobile sheet ignores it. */
    anchor?: HTMLElement | null;
    /** Names the panel for assistive technology, and heads it when it offers several kinds or shows as a sheet. */
    title: string;
    /** The agents to offer, in the order to list them; members of the target space are shown as already added. */
    agents?: readonly ChatAiAgentRead[];
    memberAgentIds?: ReadonlySet<string>;
    /** Person keys of the contacts already in the target. */
    memberContactKeys?: ReadonlySet<string>;
    /** The project people to offer, in the order to list them, or null to offer none. */
    people?: PickablePeopleRead | null;
    /** Person keys of the people already in the target. */
    memberPersonKeys?: ReadonlySet<string>;
    includeContacts?: boolean;
    includeAgents?: boolean;
    /** `single` lists people as buttons that pick one person through `onPick`, without checkboxes or a confirm button. */
    mode?: "multiple" | "single";
    /** The most people the selection may hold, or null for no bound. */
    maxSelected?: number | null;
    /** A short line above the list, such as the bound on the selection. */
    hint?: string | null;
    /** The single-choice pick the owner runs: the row it runs for shows a spinner, and a failure shows with a retry. */
    pick?: PersonPickState;
    horizontalAlign?: "start" | "end";
    /** Names the confirmation while nothing is selected. */
    confirmLabel?: string | null;
    /** Receives the selected participants; when absent the confirmation stays unavailable. */
    onConfirm?: (selection: ParticipantSelection) => void | Promise<void>;
    /** Receives the person chosen in single-choice mode. */
    onPick?: (person: PickablePerson) => void;
    onClose: () => void;
    onNewAgent?: () => void;
  } = $props();

  const AVATAR_SIZE = 22;
  const CHIP_AVATAR_SIZE = 18;
  const HEADING_ICON_SIZE = 13;
  const HEADING_ICON_STROKE = 1.6;
  const { t } = getLocalization();
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";

  let query = $state("");
  const contacts = getContacts();
  let selectedAgentIds = $state<ReadonlySet<string>>(new Set());
  let selectedContactKeys = $state<ReadonlySet<string>>(new Set());
  let selectedPersonKeys = $state<ReadonlySet<string>>(new Set());
  let addContactOpen = $state(false);
  let confirming = $state(false);

  const includePeople = $derived(people !== null);
  const oneKind = $derived(pickerOffersOneKind({ contacts: includeContacts, agents: includeAgents, people: includePeople }));
  const single = $derived(mode === "single");
  const agentGroup = $derived(participantGroup(includeAgents ? agents : [], AGENT_PARTICIPANT, memberAgentIds, selectedAgentIds, query));
  const contactGroup = $derived(participantGroup(includeContacts ? contacts.activeContacts : [], CONTACT_PARTICIPANT, memberContactKeys, selectedContactKeys, query));
  const peopleGroup = $derived(participantGroup(people?.phase === "loaded" ? people.people : [], PERSON_PARTICIPANT, memberPersonKeys, selectedPersonKeys, query));
  const contactsFailed = $derived(!contacts.loaded && !contacts.loading && contacts.error !== null);
  const selectedCount = $derived(agentGroup.selected.length + contactGroup.selected.length + peopleGroup.selected.length);
  const selectionFull = $derived(maxSelected !== null && peopleGroup.selected.length >= maxSelected);
  const searchLabel = $derived.by(() => {
    if (!oneKind) return t("contacts.picker.search");
    if (includeAgents) return t("contacts.picker.searchAgents");
    return includePeople ? t("contacts.picker.searchPeople") : t("contacts.picker.searchContacts");
  });
  /** The creation action a picker of one kind ends with, where its kind has one. */
  const creation = $derived.by((): { label: string; icon: typeof Bot; run: () => void } | null => {
    if (!oneKind) return null;
    if (includeContacts) return { label: t("contacts.picker.addContact"), icon: UserRoundPlus, run: () => { addContactOpen = true; } };
    if (includeAgents && onNewAgent) return { label: t("contacts.picker.newAgent"), icon: Bot, run: onNewAgent };
    return null;
  });
  const nestedOpen = $derived(addContactOpen);
  const confirmText = $derived(selectedCount > 0 ? t("contacts.picker.confirmCount", selectedCount) : (confirmLabel ?? t("contacts.picker.confirm")));

  onMount(() => {
    if (includeContacts) void contacts.ensureLoaded();
  });

  function withMembership(ids: ReadonlySet<string>, id: string, included: boolean): ReadonlySet<string> {
    const next = new Set(ids);
    if (included) next.add(id);
    else next.delete(id);
    return next;
  }

  function setAgentSelected(agentId: string, selected: boolean): void {
    selectedAgentIds = withMembership(selectedAgentIds, agentId, selected);
  }

  function setContactSelected(personKey: string, selected: boolean): void {
    selectedContactKeys = withMembership(selectedContactKeys, personKey, selected);
  }

  function setPersonSelected(personKey: string, selected: boolean): void {
    if (selected && selectionFull) return;
    selectedPersonKeys = withMembership(selectedPersonKeys, personKey, selected);
  }

  async function confirm(): Promise<void> {
    if (!onConfirm || selectedCount === 0 || confirming) return;
    confirming = true;
    try {
      await onConfirm({ agents: agentGroup.selected, contacts: contactGroup.selected, people: peopleGroup.selected });
    } finally {
      confirming = false;
    }
  }
</script>

{#snippet headingAction(label: string, icon: typeof Bot, mobileLayout: boolean, onclick: () => void)}
  {@const Icon = icon}
  <button type="button" class={cn("picker-heading-action", mobileLayout && "mobile")} {onclick}>
    <Icon size={HEADING_ICON_SIZE} strokeWidth={HEADING_ICON_STROKE} />
    <span>{label}</span>
  </button>
{/snippet}

{#snippet groupLabel(label: string, action: Snippet | null)}
  {#if !oneKind}
    <div class="picker-group-label menu-label">
      <span class="truncate">{label}</span>
      {#if action}{@render action()}{/if}
    </div>
  {/if}
{/snippet}

{#snippet chip(name: string, avatar: Snippet, onRemove: () => void)}
  <span class="inline-flex max-w-full items-center gap-1 rounded-full border border-border py-0.5 pr-1 pl-0.5 text-panel-detail">
    {@render avatar()}
    <span class="min-w-0 truncate" dir="auto">{name}</span>
    <button type="button" class="grid size-4 place-items-center rounded-full text-muted-foreground hover:bg-accent hover:text-foreground" aria-label={t("contacts.picker.remove", name)} onclick={onRemove}><X size={11} /></button>
  </span>
{/snippet}

{#snippet personRow(person: PickablePerson, mobileLayout: boolean)}
  {#if single}
    {@const running = pick.phase === "running" && pick.personKey === person.personKey}
    <button
      type="button"
      class={cn("menu-item gap-2.5", mobileLayout && "min-h-12 rounded-xl active:bg-accent")}
      disabled={pick.phase === "running"}
      aria-busy={running}
      data-picker-person={person.personKey}
      onclick={() => onPick?.(person)}
    >
      <SharePersonAvatar personKey={person.personKey} name={person.name} hue={person.hue} size={AVATAR_SIZE} />
      <span class="min-w-0 flex-1 truncate text-left" dir="auto">{person.name}</span>
      {#if running}<LoaderCircle size={14} class="shrink-0 animate-spin text-muted-foreground" aria-label={t("common.loading")} />{/if}
    </button>
    {#if pick.phase === "failed" && pick.person.personKey === person.personKey}
      {@const failed = pick.person}
      <Notice class="px-2 pb-1.5 text-panel-detail" message={pick.message} onRetry={() => onPick?.(failed)} retryLabel={t("contacts.picker.retry")} copy={false} />
    {/if}
  {:else}
    {@const checked = selectedPersonKeys.has(person.personKey)}
    <label class={cn("menu-item cursor-pointer gap-2.5", !checked && selectionFull && "cursor-not-allowed opacity-50")} data-picker-person={person.personKey}>
      <Checkbox {checked} disabled={!checked && selectionFull} onChange={(next) => setPersonSelected(person.personKey, next)} />
      <SharePersonAvatar personKey={person.personKey} name={person.name} hue={person.hue} size={AVATAR_SIZE} />
      <span class="min-w-0 flex-1 truncate" dir="auto">{person.name}</span>
    </label>
  {/if}
{/snippet}

{#snippet content(mobileLayout: boolean)}
  {#if mobileLayout || !oneKind}
    <div class={cn("flex items-center justify-between gap-2", mobileLayout ? "min-h-14 border-b border-border/70 px-2" : "px-3 pt-2.5 pb-1.5")}>
      <h2 class={cn("min-w-0 flex-1 truncate", mobileLayout ? "px-2 text-base font-semibold" : "text-panel-detail font-medium text-muted-foreground")}>{title}</h2>
      {#if mobileLayout}
        <button type="button" class="flex min-h-12 min-w-12 items-center justify-center rounded-xl active:bg-accent" aria-label={t("contacts.picker.close")} onclick={onClose}><X size={18} /></button>
      {/if}
    </div>
  {/if}
  <div class={cn("shrink-0 px-2", mobileLayout ? "pt-2 pb-1" : oneKind ? "pt-2 pb-1" : "pb-1")}>
    <SearchField bind:value={query} inline label={searchLabel} clearLabel={t("contacts.picker.clearSearch")} focusOnMount={!mobileLayout} />
  </div>
  {#if hint}<p class="picker-hint">{hint}</p>{/if}
  {#if !single && selectedCount > 0}
    <div class="flex flex-wrap gap-1 px-2 pb-1">
      {#each contactGroup.selected as contact (contact.publicKey)}
        {#snippet avatar()}<PersonAvatar displayName={contact.displayName} color={contact.color} size={CHIP_AVATAR_SIZE} />{/snippet}
        {@render chip(contact.displayName, avatar, () => setContactSelected(contact.publicKey, false))}
      {/each}
      {#each peopleGroup.selected as person (person.personKey)}
        {#snippet avatar()}<SharePersonAvatar personKey={person.personKey} name={person.name} hue={person.hue} size={CHIP_AVATAR_SIZE} />{/snippet}
        {@render chip(person.name, avatar, () => setPersonSelected(person.personKey, false))}
      {/each}
      {#each agentGroup.selected as agent (agent.participant.id)}
        {#snippet avatar()}<ChatParticipantAvatar participant={agent.participant} {agent} size={CHIP_AVATAR_SIZE} />{/snippet}
        {@render chip(agent.participant.displayName, avatar, () => setAgentSelected(agent.participant.id, false))}
      {/each}
    </div>
  {/if}
  <!-- Group labels stay pinned while a long list scrolls, so each group keeps its action within reach. -->
  <div use:scrollEdgeFadeAction class={cn("min-h-0 flex-1 overflow-y-auto px-1.5 pb-1", mobileLayout ? "overscroll-contain" : "picker-list")}>
    {#if includeContacts}
      {#snippet addContactAction()}{@render headingAction(t("contacts.picker.addContact"), UserRoundPlus, mobileLayout, () => { addContactOpen = true; })}{/snippet}
      {@render groupLabel(t("contacts.picker.contacts"), addContactAction)}
      {#if contactsFailed}
        <Notice class="px-2 pb-1.5 text-panel-detail" message={t("contacts.picker.contactsFailed")} onRetry={() => void contacts.refresh()} retryLabel={t("contacts.picker.retry")} copy={false} />
      {:else if !contacts.loaded}
        <Loading layout="rows" label={t("contacts.picker.loadingContacts")} />
      {:else if contactGroup.status === "empty"}
        <p class="picker-empty">{t("contacts.picker.noContacts")}</p>
      {:else if contactGroup.status === "allAdded"}
        <p class="picker-empty">{t("contacts.picker.allContactsAdded")}</p>
      {:else if contactGroup.status === "noMatches"}
        <p class="picker-empty">{t("contacts.picker.noMatches")}</p>
      {/if}
      {#each contactGroup.matching as contact (contact.publicKey)}
        <label class="menu-item cursor-pointer gap-2.5">
          <Checkbox checked={selectedContactKeys.has(contact.publicKey)} onChange={(checked) => setContactSelected(contact.publicKey, checked)} />
          <PersonAvatar displayName={contact.displayName} color={contact.color} size={AVATAR_SIZE} />
          <PersonNameLines person={contact} />
        </label>
      {/each}
    {/if}
    {#if people}
      {@render groupLabel(t("contacts.picker.people"), null)}
      {#if people.phase === "failed"}
        <Notice class="px-2 pb-1.5 text-panel-detail" message={t("contacts.picker.peopleFailed")} onRetry={people.retry} retryLabel={t("contacts.picker.retry")} copy={false} />
      {:else if people.phase === "loading"}
        <Loading layout="rows" label={t("contacts.picker.loadingPeople")} />
      {:else if peopleGroup.status === "empty"}
        <p class="picker-empty">{t("contacts.picker.noPeople")}</p>
      {:else if peopleGroup.status === "allAdded"}
        <p class="picker-empty">{t("contacts.picker.allPeopleAdded")}</p>
      {:else if peopleGroup.status === "noMatches"}
        <p class="picker-empty">{t("contacts.picker.noMatches")}</p>
      {/if}
      {#each peopleGroup.matching as person (person.personKey)}
        {@render personRow(person, mobileLayout)}
      {/each}
    {/if}
    {#if includeAgents}
      {#snippet newAgentAction()}{#if onNewAgent}{@render headingAction(t("contacts.picker.newAgent"), Bot, mobileLayout, onNewAgent)}{/if}{/snippet}
      {@render groupLabel(t("contacts.picker.agents"), newAgentAction)}
      {#if agentGroup.status === "empty"}
        <p class="picker-empty">{t("contacts.picker.noAgents")}</p>
      {:else if agentGroup.status === "allAdded"}
        <p class="picker-empty">{t("contacts.picker.allAdded")}</p>
      {:else if agentGroup.status === "noMatches"}
        <p class="picker-empty">{t("contacts.picker.noMatches")}</p>
      {/if}
      {#each agentGroup.matching as agent (agent.participant.id)}
        <label class="menu-item cursor-pointer gap-2.5">
          <Checkbox checked={selectedAgentIds.has(agent.participant.id)} onChange={(checked) => setAgentSelected(agent.participant.id, checked)} />
          <ChatParticipantAvatar participant={agent.participant} {agent} size={AVATAR_SIZE} />
          <span class="min-w-0 flex-1 truncate" dir="auto">{agent.participant.displayName}</span>
          {#if agentNeedsSetupHere(agent.configurationState)}
            <span class="max-w-[45%] truncate text-panel-detail text-muted-foreground">{t("chat.organization.needsSetup")}</span>
          {/if}
        </label>
      {/each}
    {/if}
  </div>
  {#if creation}
    {@const Icon = creation.icon}
    <div class={cn("relative z-10 shrink-0 bg-popover", mobileLayout ? "p-2" : "p-1.5")}>
      <div class="pointer-events-none absolute inset-x-1.5 top-0 border-t border-border/70" aria-hidden="true"></div>
      <button type="button" class={cn("menu-item justify-center gap-1.5", mobileLayout && "min-h-12 rounded-xl text-sm active:bg-accent")} data-picker-create onclick={creation.run}>
        <Icon size={HEADING_ICON_SIZE} strokeWidth={HEADING_ICON_STROKE} />
        <span>{creation.label}</span>
      </button>
    </div>
  {/if}
  {#if !single}
    <div class={cn("relative z-10 flex shrink-0 items-center justify-end gap-2 bg-popover px-3", mobileLayout ? "py-3" : "py-2")}>
      <div class="pointer-events-none absolute inset-x-1.5 top-0 border-t border-border/70" aria-hidden="true"></div>
      {#if selectedCount > 0}
        <span class="min-w-0 flex-1 truncate text-panel-detail text-muted-foreground">{t("contacts.picker.selected", selectedCount)}</span>
      {/if}
      <button type="button" class="picker-button" onclick={onClose}>{t("contacts.picker.cancel")}</button>
      {#if onConfirm}
        <button type="button" class="picker-button primary" disabled={selectedCount === 0 || confirming} onclick={() => void confirm()}>{confirmText}</button>
      {:else}
        <button type="button" class="picker-button primary control-unavailable" aria-disabled="true">{confirmText}</button>
      {/if}
    </div>
  {/if}
{/snippet}

{#if mobileShell}
  <ProjectPickerMobileDialog label={title} closeLabel={t("contacts.picker.close")} {onClose}>
    <div class="surface-floating flex h-full min-h-0 flex-col overflow-hidden rounded-2xl" data-floating-root data-app-floating-surface>
      {@render content(true)}
    </div>
  </ProjectPickerMobileDialog>
{:else if anchor}
  <div
    use:floatPanel={{ anchor, width: FLOATING_WIDTH.lg, horizontalAlign, dismissEnabled: !nestedOpen, onDismiss: onClose }}
    class="surface-floating fixed z-80 flex flex-col overflow-hidden outline-none"
    role="dialog"
    aria-label={title}
    tabindex="-1"
    data-floating-root
    data-app-floating-surface
  >
    {@render content(false)}
  </div>
{/if}

{#if addContactOpen}
  <AddContactDialog onClose={() => { addContactOpen = false; }} />
{/if}

<style>
  .picker-list { max-height: min(22rem, 55vh); }
  .picker-group-label { position: sticky; top: 0; z-index: 1; display: flex; align-items: center; justify-content: space-between; gap: 0.5rem; padding-block: 0.25rem; background: var(--popover); }
  .picker-empty { padding: 0.125rem 0.5rem 0.375rem; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); }
  .picker-hint { padding: 0 0.75rem 0.25rem; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); }
  .picker-heading-action { display: inline-flex; min-height: 1.25rem; flex: 0 0 auto; align-items: center; gap: 0.3rem; border-radius: var(--floating-item-radius); padding-inline: 0.25rem; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; white-space: nowrap; transition: color 120ms ease; }
  .picker-heading-action:hover { color: var(--foreground); }
  .picker-heading-action.mobile { min-height: 2.5rem; padding-inline: 0.5rem; font-size: 0.875rem; }
  .picker-heading-action.mobile:active { background: var(--accent); }
  .picker-button { display: inline-flex; height: 1.75rem; flex: 0 0 auto; align-items: center; justify-content: center; gap: 0.375rem; border: 1px solid var(--border); border-radius: 0.375rem; padding-inline: 0.625rem; color: var(--foreground); font-size: calc(0.8rem * var(--type-scale)); font-weight: 500; transition: background-color 120ms ease; }
  .picker-button:hover:not(:disabled) { background: var(--accent); }
  .picker-button.primary { border-color: transparent; background: var(--primary); color: var(--primary-foreground); }
  .picker-button.primary:hover:not(:disabled) { background: color-mix(in srgb, var(--primary) 90%, transparent); }
  .picker-button:disabled { cursor: not-allowed; opacity: 0.5; }
  @media (pointer: coarse) {
    .picker-button { height: 2.5rem; }
  }
</style>
