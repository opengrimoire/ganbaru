<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import Bot from "@lucide/svelte/icons/bot";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import X from "@lucide/svelte/icons/x";
  import { agentNeedsSetupHere } from "$lib/chat/agents/agent-setup";
  import type { ChatAiAgentRead } from "$lib/chat/contracts";
  import ChatParticipantAvatar from "$lib/components/chat/identity/ChatParticipantAvatar.svelte";
  import ProjectPickerMobileDialog from "$lib/components/projects/pickers/ProjectPickerMobileDialog.svelte";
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
  import { AGENT_PARTICIPANT, CONTACT_PARTICIPANT, participantGroup, type ParticipantSelection } from "./model";
  import PersonAvatar from "./PersonAvatar.svelte";
  import PersonNameLines from "./PersonNameLines.svelte";

  /**
   * The one member picker: contacts and agents in one searchable list with multi-selection chips, the way
   * messaging apps build a group. Each group label carries its own creation action, so the list holds only participants. Desktop anchors it to its trigger; the mobile shell shows it as a sheet.
   */
  let {
    anchor = null,
    title,
    agents = [],
    memberAgentIds = new Set<string>(),
    memberContactKeys = new Set<string>(),
    includeContacts = true,
    includeAgents = false,
    horizontalAlign = "end",
    confirmLabel = null,
    onConfirm,
    onClose,
    onNewAgent,
  }: {
    /** Trigger the desktop panel anchors to; the mobile sheet ignores it. */
    anchor?: HTMLElement | null;
    title: string;
    /** Every agent of the vault; members of the target space are shown as already added. */
    agents?: readonly ChatAiAgentRead[];
    memberAgentIds?: ReadonlySet<string>;
    /** Person keys of the contacts already in the target. */
    memberContactKeys?: ReadonlySet<string>;
    includeContacts?: boolean;
    includeAgents?: boolean;
    horizontalAlign?: "start" | "end";
    confirmLabel?: string | null;
    /** Receives the selected agents and contacts; when absent the confirmation stays unavailable. */
    onConfirm?: (selection: ParticipantSelection) => void | Promise<void>;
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
  let addContactOpen = $state(false);
  let confirming = $state(false);

  const agentGroup = $derived(participantGroup(includeAgents ? agents : [], AGENT_PARTICIPANT, memberAgentIds, selectedAgentIds, query));
  const contactGroup = $derived(participantGroup(includeContacts ? contacts.activeContacts : [], CONTACT_PARTICIPANT, memberContactKeys, selectedContactKeys, query));
  const contactsFailed = $derived(!contacts.loaded && !contacts.loading && contacts.error !== null);
  const selectedCount = $derived(agentGroup.selected.length + contactGroup.selected.length);
  const searchLabel = $derived.by(() => {
    if (!includeAgents) return t("contacts.picker.searchContacts");
    return includeContacts ? t("contacts.picker.search") : t("contacts.picker.searchAgents");
  });
  const nestedOpen = $derived(addContactOpen);
  const confirmText = $derived(selectedCount > 0 ? t("contacts.picker.confirmCount", selectedCount) : (confirmLabel ?? t("contacts.picker.confirm")));

  onMount(() => {
    if (includeContacts) void contacts.ensureLoaded();
  });

  function agentDetail(agent: ChatAiAgentRead): string {
    if (agentNeedsSetupHere(agent.configurationState)) return t("chat.organization.needsSetup");
    return t("chat.organization.aiAgent");
  }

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

  async function confirm(): Promise<void> {
    if (!onConfirm || selectedCount === 0 || confirming) return;
    confirming = true;
    try {
      await onConfirm({ agents: agentGroup.selected, contacts: contactGroup.selected });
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

{#snippet chip(name: string, avatar: Snippet, onRemove: () => void)}
  <span class="inline-flex max-w-full items-center gap-1 rounded-full border border-border py-0.5 pr-1 pl-0.5 text-panel-detail">
    {@render avatar()}
    <span class="min-w-0 truncate" dir="auto">{name}</span>
    <button type="button" class="grid size-4 place-items-center rounded-full text-muted-foreground hover:bg-accent hover:text-foreground" aria-label={t("contacts.picker.remove", name)} onclick={onRemove}><X size={11} /></button>
  </span>
{/snippet}

{#snippet content(mobileLayout: boolean)}
  <div class={cn("flex items-center justify-between gap-2", mobileLayout ? "min-h-14 border-b border-border/70 px-2" : "px-3 pt-2.5 pb-1.5")}>
    <h2 class={cn("min-w-0 flex-1 truncate", mobileLayout ? "px-2 text-base font-semibold" : "text-panel-detail font-medium text-muted-foreground")}>{title}</h2>
    {#if mobileLayout}
      <button type="button" class="flex min-h-12 min-w-12 items-center justify-center rounded-xl active:bg-accent" aria-label={t("contacts.picker.close")} onclick={onClose}><X size={18} /></button>
    {/if}
  </div>
  <div class={cn("shrink-0 px-2", mobileLayout ? "pt-2 pb-1" : "pb-1")}>
    <SearchField bind:value={query} inline label={searchLabel} clearLabel={t("contacts.picker.clearSearch")} focusOnMount={!mobileLayout} />
  </div>
  {#if selectedCount > 0}
    <div class="flex flex-wrap gap-1 px-2 pb-1">
      {#each contactGroup.selected as contact (contact.publicKey)}
        {#snippet avatar()}<PersonAvatar displayName={contact.displayName} color={contact.color} size={CHIP_AVATAR_SIZE} />{/snippet}
        {@render chip(contact.displayName, avatar, () => setContactSelected(contact.publicKey, false))}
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
      <div class="picker-group-label menu-label">
        <span class="truncate">{t("contacts.picker.contacts")}</span>
        {@render headingAction(t("contacts.picker.addContact"), UserRoundPlus, mobileLayout, () => { addContactOpen = true; })}
      </div>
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
    {#if includeAgents}
      <div class="picker-group-label menu-label">
        <span class="truncate">{t("contacts.picker.agents")}</span>
        {#if onNewAgent}{@render headingAction(t("contacts.picker.newAgent"), Bot, mobileLayout, onNewAgent)}{/if}
      </div>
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
          <span class="max-w-[45%] truncate text-panel-detail text-muted-foreground">{agentDetail(agent)}</span>
        </label>
      {/each}
    {/if}
  </div>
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
