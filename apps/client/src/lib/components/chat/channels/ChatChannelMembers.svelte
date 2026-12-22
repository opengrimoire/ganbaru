<script lang="ts">
  import Bot from "@lucide/svelte/icons/bot";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import X from "@lucide/svelte/icons/x";
  import * as chatApi from "$lib/api/chat";
  import { CollaborationError, leavePrivateChannel, setChannelAdmin, stopSharingScope, type ChannelPerson } from "$lib/api/collaboration";
  import { agentLabel } from "$lib/chat/agents/agent-model";
  import { agentsInSettingsOrder } from "$lib/chat/agents/agent-order";
  import { agentNeedsSetupHere } from "$lib/chat/agents/agent-setup";
  import { summarizeChannelMembers } from "$lib/chat/agents/channel-members";
  import { adminCandidates, channelAdminView, type ChannelPersonRow } from "$lib/chat/channel-admins";
  import { peopleInTierOrder, projectMemberTier, type PersonTier, type TieredPerson } from "$lib/chat/channel-people";
  import type { ChatAiAgentRead, ChatChannelRead } from "$lib/chat/contracts";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import ChatParticipantAvatar from "$lib/components/chat/identity/ChatParticipantAvatar.svelte";
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import MemberRoleChip from "$lib/components/contacts/MemberRoleChip.svelte";
  import MemberRoleSelect from "$lib/components/contacts/MemberRoleSelect.svelte";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import type { ParticipantSelection } from "$lib/components/contacts/model";
  import ParticipantPicker from "$lib/components/contacts/ParticipantPicker.svelte";
  import ConnectivityLine from "$lib/components/invitations/ConnectivityLine.svelte";
  import { listedPersonKeys, readOnlyRow, type AccessRow } from "$lib/components/sharing/access-list";
  import { NO_ROW_EDITOR, rowEditorFor, withRowEditor } from "$lib/components/sharing/row-editor";
  import { createScopeSharing } from "$lib/components/sharing/scope-sharing.svelte";
  import ShareAccessRow from "$lib/components/sharing/ShareAccessRow.svelte";
  import ShareCodesFooter from "$lib/components/sharing/ShareCodesFooter.svelte";
  import ShareFirstShare from "$lib/components/sharing/ShareFirstShare.svelte";
  import ShareLapsedChanges from "$lib/components/sharing/ShareLapsedChanges.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import SharePlaceNotice from "$lib/components/sharing/SharePlaceNotice.svelte";
  import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import UnavailableAction from "$lib/components/ui/UnavailableAction.svelte";
  import { ownRowName } from "$lib/contacts/names";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { getProjectRoster } from "$lib/stores/project-roster.svelte";
  import { getSyncAuthorityState } from "$lib/stores/sync-authority.svelte";
  import { moveMenuFocus } from "$lib/utils/menu-keyboard";
  import { escapeMenuSubmenu, forwardMenuSubmenuKey } from "$lib/utils/menu-submenu";
  import ChatMemberSection from "./ChatMemberSection.svelte";

  /**
   * The people and agents of an existing channel, where every change applies at once: who has access, invitations and
   * codes, private channel admins, the agents that answer in it, and leaving or stopping sharing.
   */
  let {
    channel,
    onOpenAgentSettings,
    onNewAgent,
    onClose,
  }: {
    channel: ChatChannelRead;
    onOpenAgentSettings: () => void;
    /** Sets up a provider for a new agent, which leaves the dialog for Settings. */
    onNewAgent: () => void;
    onClose: () => void;
  } = $props();

  const AVATAR_SIZE = 26;
  const chat = useChat();
  const contacts = getContacts();
  const preferences = getPreferences();
  const projectPeople = getProjectPeople();
  const projectRoster = getProjectRoster();
  const syncAuthority = getSyncAuthorityState();
  const localization = getLocalization();
  const { t } = localization;

  const share = createScopeSharing({
    scope: () => ({ kind: "chat_channel", rootKey: channel.id }),
    title: () => channel.name,
    onClose: () => onClose(),
  });
  const { sharing, desktopActions } = share;

  let addPeopleButton = $state<HTMLButtonElement | null>(null);
  let addAgentsButton = $state<HTMLButtonElement | null>(null);
  let picker = $state<"people" | "agents" | null>(null);
  /** What waits for the first share's confirmation: the people picked, or an invite code. */
  let firstShare = $state.raw<{ kind: "none" } | { kind: "people"; selection: ParticipantSelection } | { kind: "code" }>({ kind: "none" });
  /** The agent or admin change that runs, one at a time. */
  let busy = $state(false);
  let agentsError = $state<string | null>(null);
  let peopleError = $state<string | null>(null);
  /**
   * The leave in progress: picking the next admin, with whether a delete already stopped sharing the channel, or the
   * leave or delete request running.
   */
  let leaving = $state<
    { phase: "idle" } | { phase: "picking"; successorKey: string | null; stopped: boolean } | { phase: "running" } | { phase: "deleting" }
  >({ phase: "idle" });

  const projectId = $derived(channel.projectId);
  const isPrivateChannel = $derived(channel.audience !== "project");
  const compareNames = $derived(new Intl.Collator(localization.locale, { sensitivity: "base" }).compare);
  const unknownPersonName = $derived(t("chat.organization.unknownPerson"));

  /** The people and admins of a private channel, null for any other channel. */
  const admins = $derived(share.access === null ? null : channelAdminView(share.access));
  const adminByKey = $derived(new Map((admins?.people ?? []).map((person) => [person.personKey, person])));

  /** A row of the People section: someone the channel's access lists, or a project member of a channel not shared on its own. */
  type PeopleRow =
    | { kind: "access"; row: AccessRow }
    | (TieredPerson & { kind: "project"; hue: number });

  /** Whether the section lists the project's members, because the channel itself has no access list yet. */
  const listsProject = $derived(share.hidden || share.isPrivate);
  const projectRead = $derived(listsProject && !isPrivateChannel ? projectPeople.read(projectId) : null);

  $effect(() => {
    if (listsProject && !isPrivateChannel) projectPeople.ensure(projectId);
  });

  function selfRow(tier: PersonTier): PeopleRow & TieredPerson {
    return {
      kind: "project",
      hue: 0,
      tier,
      isSelf: true,
      personKey: contacts.identity?.publicKey ?? "",
      name: ownRowName(preferences.profileDisplayName, { suffix: t("chat.organization.youSuffix"), alone: t("contacts.you") }),
    };
  }

  const peopleSection = $derived.by((): { phase: "loading" } | { phase: "failed"; message: string; retry: (() => unknown) | undefined } | { phase: "loaded"; rows: PeopleRow[] } => {
    const flow = share.flow;
    if (flow.phase === "loadFailed" && !share.hidden) {
      return { phase: "failed", message: share.errorText(flow.error.code), retry: sharing.canRetry ? () => sharing.retry() : undefined };
    }
    if (!share.hidden && share.access === null) return { phase: "loading" };
    if (!listsProject) return { phase: "loaded", rows: share.rows.map((row) => ({ kind: "access", row: rowWithAdminActions(row) })) };
    if (isPrivateChannel) return { phase: "loaded", rows: [selfRow("administrator")] };
    const read = projectRead;
    if (read === null || read.phase === "idle") return { phase: "loaded", rows: [selfRow("owner")] };
    if (read.phase === "failed") {
      return { phase: "failed", message: t("collaboration.privateChat.membersFailed"), retry: () => projectPeople.reload(projectId) };
    }
    const members = read.phase === "loaded" ? read.access.members : read.previous?.kind === "access" ? read.previous.access.members : null;
    if (members === null) return { phase: "loading" };
    const active = members.filter((member) => member.status === "active");
    const self = active.find((member) => member.isSelf);
    const others = active.filter((member) => !member.isSelf).map((member) => ({
      kind: "project" as const,
      hue: member.hue,
      tier: projectMemberTier(member),
      isSelf: false,
      personKey: member.personKey,
      name: member.name ?? unknownPersonName,
    }));
    return { phase: "loaded", rows: peopleInTierOrder([selfRow(self ? projectMemberTier(self) : "owner"), ...others], compareNames) };
  });

  /**
   * Whether every read behind the first view has an answer or an error to show: the access, what sharing would share,
   * the open codes, the project's people, and, for a shared channel, the devices its delivery line depends on.
   */
  export function isComplete(): boolean {
    const { phase } = share.flow;
    if (phase === "closed" || phase === "loading") return false;
    if (share.summaryRead?.status === "loading" || share.codesState?.list.kind === "loading") return false;
    if (peopleSection.phase === "loading" || projectRead?.phase === "idle") return false;
    return share.access?.delivery === undefined || !share.access.isOwner || syncAuthority.settled;
  }

  /** Opens the agent picker, for a dialog restored after a detour through Settings. */
  export function openAgentPicker(): void {
    picker = "agents";
  }

  /** In a private channel its admins decide who is removed, and leaving goes through the step that names the next admin. */
  function rowWithAdminActions(row: AccessRow): AccessRow {
    if (admins === null) return row;
    if (row.isSelf) return { ...row, actions: { ...row.actions, remove: false } };
    const person = adminByKey.get(row.personKey);
    return person === undefined ? row : { ...row, actions: { ...row.actions, remove: person.canRemove } };
  }

  function rowKey(entry: PeopleRow): string {
    return entry.kind === "access" ? entry.row.key : `project:${entry.personKey}`;
  }

  function rowName(entry: PeopleRow): string {
    return entry.kind === "access" ? share.rowName(entry.row) : entry.name;
  }

  function tierLabel(tier: PersonTier): string | null {
    if (tier === "owner") return t("contacts.role.owner");
    return tier === "administrator" ? t("contacts.role.administrator") : null;
  }

  /** Whether a person may be added from here, with the reason when the button shows but can't be used. */
  const addPeople = $derived.by((): { kind: "hidden" } | { kind: "blocked"; reason: string } | { kind: "ready" } => {
    if (share.view === null) return { kind: "hidden" };
    if (admins?.frozen) return { kind: "blocked", reason: t("chat.organization.channelFrozen") };
    if (isPrivateChannel) return { kind: "blocked", reason: t("chat.organization.privatePeopleFixed") };
    if (share.shareBlock !== null) return { kind: "blocked", reason: t(`collaboration.share.block.${share.shareBlock}`) };
    if (!share.view.canInvite) return { kind: "hidden" };
    if (!desktopActions) return { kind: "blocked", reason: t("collaboration.share.desktopOnly") };
    if (!share.view.anchoredHere) return { kind: "blocked", reason: t("collaboration.share.anchoredElsewhere") };
    return { kind: "ready" };
  });
  const inviting = $derived(share.isPending({ kind: "invite" }));

  /** The first invite or code shares the channel, so it waits until the person sees what that shares. */
  function invite(selection: ParticipantSelection): void {
    picker = null;
    if (share.isPrivate) firstShare = { kind: "people", selection };
    else void share.addPeople(selection);
  }

  function requestCode(): void {
    if (share.isPrivate) firstShare = { kind: "code" };
    else void share.generateCode();
  }

  async function confirmFirstShare(): Promise<void> {
    const pending = firstShare;
    if (pending.kind === "none" || !share.canStartInvite || sharing.blocked) return;
    if (pending.kind === "people") await share.addPeople(pending.selection);
    else await share.generateCode();
    firstShare = { kind: "none" };
  }

  function peopleFailure(cause: unknown): string {
    return cause instanceof CollaborationError
      ? t(`collaboration.share.error.${cause.code}`)
      : chatErrorMessage(cause, t("chatErrors.actions.membersAction"));
  }

  async function changeAdmin(person: ChannelPersonRow, admin: boolean): Promise<void> {
    if (busy || person.admin === admin) return;
    busy = true;
    peopleError = null;
    try {
      await setChannelAdmin(channel.id, person.personKey, admin);
      await sharing.refresh();
    } catch (cause: unknown) {
      peopleError = peopleFailure(cause);
    } finally {
      busy = false;
    }
  }

  /** Whether the viewer is the last admin and nobody else is in the channel, so the next admin comes from the project. */
  const alone = $derived(admins !== null && admins.leaveNeedsSuccessor && admins.people.length === 0);
  const successorsRead = $derived(alone && leaving.phase !== "idle" ? projectPeople.read(projectId) : null);
  /** The people the viewer may name as the next admin: the channel's people, or project members outside it when alone. */
  const nextAdmins = $derived.by((): ChannelPerson[] => {
    if (!admins?.leaveNeedsSuccessor) return [];
    if (!alone) return admins.successors.map(({ personKey, name }) => ({ personKey, name }));
    if (successorsRead?.phase !== "loaded") return [];
    const blocked = new Set(contacts.blocked.map((contact) => contact.publicKey));
    return adminCandidates(successorsRead.access.members, new Set(), blocked);
  });
  const pickedSuccessor = $derived(leaving.phase === "picking" ? (leaving.successorKey ?? nextAdmins[0]?.personKey ?? null) : null);
  const leaveBusy = $derived(leaving.phase === "running" || leaving.phase === "deleting");
  const canStopSharing = $derived(desktopActions && share.view !== null && share.view.canStopSharing && share.view.anchoredHere);

  /** Opens the leave step: the last admin picks the next one there, and anyone else confirms. */
  function startLeave(): void {
    if (admins === null || leaving.phase !== "idle") return;
    if (alone) projectPeople.ensure(projectId);
    leaving = { phase: "picking", successorKey: null, stopped: false };
  }

  async function leave(): Promise<void> {
    const current = leaving;
    const successorKey = pickedSuccessor;
    if (admins === null || current.phase !== "picking") return;
    if (admins.leaveNeedsSuccessor && successorKey === null) return;
    leaving = { phase: "running" };
    peopleError = null;
    try {
      await leavePrivateChannel(channel.id, admins.leaveNeedsSuccessor ? successorKey : null);
      onClose();
    } catch (cause: unknown) {
      peopleError = peopleFailure(cause);
      leaving = current;
    }
  }

  /** Deletes a channel nobody else is in once confirmed: it stops being shared and moves to the archive. */
  async function deleteChannel(): Promise<void> {
    const target = channel;
    if (leaving.phase !== "picking") return;
    const confirmed = await requestConfirmation({
      title: t("chat.organization.deleteChannelTitle", target.name),
      message: t("chat.organization.deleteChannelMessage"),
      confirmLabel: t("chat.organization.deleteChannel"),
      danger: true,
    });
    const current = leaving;
    if (!confirmed || current.phase !== "picking") return;
    leaving = { phase: "deleting" };
    peopleError = null;
    let stopped = current.stopped;
    try {
      if (!stopped) {
        await stopSharingScope({ kind: "chat_channel", rootKey: target.id });
        stopped = true;
      }
      await chat.archiveChannel(target);
      onClose();
    } catch (cause: unknown) {
      peopleError = peopleFailure(cause);
      leaving = { ...current, stopped };
    }
  }

  const memberAgentIds = $derived(summarizeChannelMembers(channel.memberships).agentIds);
  /** Every agent in the order Settings > Agents > Providers lists them. */
  const orderedAgents = $derived(agentsInSettingsOrder(
    chat.agents,
    chat.settings?.providerFamilies ?? [],
    chat.settings?.providerInstances ?? [],
    Date.now(),
    compareNames,
  ));
  const memberAgents = $derived(orderedAgents.filter((agent) => memberAgentIds.has(agent.participant.id)));
  /** The agents the picker offers: those on the project's roster, none until the roster is read. */
  const offeredAgents = $derived.by(() => {
    const ids = projectRoster.offeredIds(projectId);
    return ids === null ? [] : orderedAgents.filter((agent) => ids.has(agent.participant.id));
  });

  $effect(() => {
    if (picker === "agents") projectRoster.refresh(projectId);
  });

  /** Runs one change of the channel's agents, then reads them again, also when only a part of it applied. */
  async function changeAgents(change: () => Promise<boolean>): Promise<void> {
    if (busy) return;
    const channelId = channel.id;
    busy = true;
    agentsError = null;
    try {
      if (await change()) {
        chat.agentSettingsChanged(channelId);
        await chat.channelAgentsChanged(channelId);
      }
    } catch (cause: unknown) {
      agentsError = chatErrorMessage(cause, t("chatErrors.actions.membersAction"));
    } finally {
      busy = false;
    }
  }

  function addAgents({ agents }: ParticipantSelection): Promise<void> {
    const channelId = channel.id;
    picker = null;
    return changeAgents(async () => {
      for (const agent of agents) await chatApi.addChatChannelAgent({ channelId, agentId: agent.participant.id });
      return agents.length > 0;
    });
  }

  /** Removes an agent, asking first when that stops work it is doing. */
  function removeAgent(agent: ChatAiAgentRead): Promise<void> {
    const target = { channelId: channel.id, agentId: agent.participant.id };
    return changeAgents(async () => {
      const preview = await chatApi.previewChatChannelMembershipRemoval(target);
      if (preview.willRevokeActiveWork) {
        const confirmed = await requestConfirmation({
          title: t("chat.organization.removeAgentTitle", agent.participant.displayName),
          message: t("chat.organization.removeAgentImpact", preview.activeAssignmentCount, preview.activeAuthorizationCount),
          confirmLabel: t("chat.organization.removeAgentConfirm"),
          danger: true,
        });
        if (!confirmed) return false;
      }
      await chatApi.removeChatChannelAgent(target);
      return true;
    });
  }

  /**
   * Takes the keys an open row menu needs, since the dialog's keyboard layer stops keys before they reach elements.
   *
   * @returns Whether the key was used here, so the dialog leaves it alone.
   */
  export function handleKeydown(event: KeyboardEvent): boolean {
    if (event.key === "Escape") {
      if (escapeMenuSubmenu(document.activeElement)) return true;
      if (share.editor.kind !== "none") {
        share.editor = NO_ROW_EDITOR;
        return true;
      }
      if (firstShare.kind !== "none" && !sharing.busy) {
        firstShare = { kind: "none" };
        return true;
      }
      return false;
    }
    if (share.editor.kind !== "menu") return false;
    if (forwardMenuSubmenuKey(event)) return true;
    const menu = document.querySelector<HTMLElement>("[data-share-row-menu]");
    if (menu === null || !moveMenuFocus(menu, event.key)) return false;
    event.preventDefault();
    return true;
  }
</script>

{#snippet peopleStatus()}
  {#if peopleSection.phase === "failed"}
    <Notice class="text-panel-detail" message={peopleSection.message} onRetry={peopleSection.retry} retryLabel={t("collaboration.share.retry")} copy={false} />
  {:else}
    <Loading layout="rows" rows={2} label={t("contacts.picker.loadingPeople")} />
  {/if}
{/snippet}

{#snippet personRow(entry: PeopleRow)}
  {#if entry.kind === "project"}
    {@const roleLabel = tierLabel(entry.tier)}
    <MemberRow name={entry.name}>
      {#snippet avatar()}
        {#if entry.isSelf}<LocalPersonAvatar size={AVATAR_SIZE} />
        {:else}<SharePersonAvatar personKey={entry.personKey} name={entry.name} hue={entry.hue} size={AVATAR_SIZE} />{/if}
      {/snippet}
      {#snippet trailing()}{#if roleLabel}<MemberRoleChip label={roleLabel} />{/if}{/snippet}
    </MemberRow>
  {:else if share.view !== null}
    {@const row = entry.row}
    {@const person = adminByKey.get(row.personKey)}
    {@const admin = row.isSelf ? (admins?.viewerIsAdmin ?? false) : (person?.admin ?? false)}
    {#snippet channelRole()}
      {#if person?.canChangeAdmin && desktopActions}
        <MemberRoleSelect ariaLabel={t("contacts.role.label")} roles={["administrator", "member"]} value={person.admin ? "administrator" : "member"} onChange={(role) => void changeAdmin(person, role === "administrator")} />
      {:else if admin}
        <MemberRoleChip label={t("contacts.role.administrator")} />
      {/if}
    {/snippet}
    <ShareAccessRow
      row={desktopActions ? row : readOnlyRow(row)}
      displayName={share.rowName(row)}
      fullName={share.rowFullName(row)}
      grantableLevels={share.view.grantableLevels}
      ownAccessEndsAt={share.view.ownAccessEndsAt}
      anchoredHere={share.view.anchoredHere}
      ownershipOffered={share.sentOffers.has(row.personKey)}
      disabled={sharing.blocked || busy}
      pending={share.isPending({ kind: "row", key: row.key })}
      failure={share.failureAt({ kind: "row", key: row.key })}
      editor={rowEditorFor(share.editor, row.key)}
      role={admins !== null && (row.isSelf || person !== undefined) ? channelRole : undefined}
      onEditorChange={(next) => { share.editor = withRowEditor(row.key, next); }}
      onAction={(action) => share.rowAction(row, action)}
    />
  {/if}
{/snippet}

{#snippet codes()}<ShareCodesFooter {share} onGenerate={requestCode} />{/snippet}

<ChatMemberSection
  heading={t("chat.organization.people")}
  rows={peopleSection.phase === "loaded" ? peopleSection.rows : []}
  key={rowKey}
  {rowName}
  others={(count) => t("chat.organization.otherMembers", count)}
  avatarSize={AVATAR_SIZE}
  status={peopleSection.phase === "loaded" ? null : peopleStatus}
  row={personRow}
  footer={firstShare.kind === "none" && addPeople.kind !== "blocked" ? codes : null}
>
  {#snippet action()}
    {#if addPeople.kind === "ready"}
      <button bind:this={addPeopleButton} type="button" class="row-text-action" aria-haspopup="dialog" aria-expanded={picker === "people"} aria-busy={inviting} disabled={sharing.blocked || firstShare.kind !== "none"} data-add-people onclick={() => { picker = "people"; }}>{#if inviting}<Loading layout="inline" delay={0} />{:else}<UserRoundPlus size={13} />{/if}{t("chat.organization.addPeople")}</button>
    {:else if addPeople.kind === "blocked"}
      <UnavailableAction class="row-text-action" reason={addPeople.reason} data-add-people><UserRoundPlus size={13} />{t("chat.organization.addPeople")}</UnavailableAction>
    {/if}
  {/snippet}
</ChatMemberSection>

{#if firstShare.kind !== "none" && share.summaryRead !== null && share.choice !== null}
  <div class="grid gap-2" data-first-share>
    <ShareFirstShare
      summary={share.summaryRead}
      project={false}
      choice={share.choice}
      membership={sharing.membership}
      kept={sharing.keepSeparate}
      disabled={sharing.blocked}
      onChooseMembership={(membership) => sharing.chooseMembership(membership)}
      onKeepSeparate={(earlier, separate) => sharing.setKeepSeparate(earlier, separate)}
      onRetrySummary={() => sharing.retrySummary()}
    />
    <div class="flex justify-end gap-2">
      <button type="button" class="chat-secondary-button" disabled={sharing.blocked} onclick={() => { firstShare = { kind: "none" }; }}>{t("common.cancel")}</button>
      <button type="button" class="chat-primary-button" disabled={sharing.blocked || !share.canStartInvite} onclick={() => void confirmFirstShare()}>{#if sharing.busy}<LoaderCircle size={14} class="animate-spin" />{/if}{t("collaboration.share.title")}</button>
    </div>
  </div>
{/if}

{#if share.access?.sharing === "pending"}
  {#if share.flow.phase === "ready" && share.flow.result.kind === "finishStalled"}
    <Notice class="text-panel-detail" message={t("collaboration.share.finishStalled")} onRetry={() => sharing.retry()} retryLabel={t("collaboration.share.retry")} copy={false} />
  {:else if share.failureAt({ kind: "finish" }) === null}
    <Loading layout="inline" delay={0} label={t("collaboration.share.finishing")} showLabel />
  {/if}
{/if}
<SharePlaceNotice {share} place={{ kind: "finish" }} />
<SharePlaceNotice {share} place={{ kind: "invite" }} />
<SharePlaceNotice {share} place={{ kind: "list" }} />
<ShareLapsedChanges {share} />
{#if share.access?.sharing === "shared"}
  {#snippet waitLine()}
    {#if share.changesWait}
      {#key share.changesFlash}<p class="text-panel-detail text-muted-foreground" class:attention-flash={share.changesFlash > 0}>{t("collaboration.share.changesWait")}</p>{/key}
    {/if}
  {/snippet}
  <ConnectivityLine class="text-panel-detail" delivery={share.access.delivery} isOwner={share.access.isOwner} onRefresh={() => sharing.refresh()} onBeforeOpen={onClose} fallback={waitLine} />
{/if}

<ChatMemberSection
  heading={t("chat.organization.agents")}
  rows={memberAgents}
  key={(agent) => agent.participant.id}
  rowName={(agent) => agentLabel(t, agent.participant, chat.agentsWithoutModel)}
  others={(count) => t("chat.organization.otherAgents", count)}
  empty={t("chat.organization.noAgentsInChannel")}
  avatarSize={AVATAR_SIZE}
>
  {#snippet action()}
    <div class="flex items-center">
      <button type="button" class="member-icon-button" aria-label={t("chat.agentAccess.title")} data-app-tooltip={t("chat.agentAccess.title")} data-agent-settings onclick={onOpenAgentSettings}><Settings2 size={14} /></button>
      <button bind:this={addAgentsButton} type="button" class="row-text-action" aria-haspopup="dialog" aria-expanded={picker === "agents"} disabled={busy} data-add-agents onclick={() => { picker = "agents"; }}><Bot size={13} />{t("chat.organization.addAgents")}</button>
    </div>
  {/snippet}
  {#snippet row(agent)}
    <MemberRow name={agentLabel(t, agent.participant, chat.agentsWithoutModel)} detail={agentNeedsSetupHere(agent.configurationState) ? t("chat.organization.needsSetup") : null}>
      {#snippet avatar()}<ChatParticipantAvatar participant={agent.participant} {agent} size={AVATAR_SIZE} />{/snippet}
      {#snippet trailing()}
        <button type="button" class="member-icon-button" aria-label={t("chat.organization.removeAgent", agent.participant.displayName)} disabled={busy} onclick={() => void removeAgent(agent)}><X size={14} /></button>
      {/snippet}
    </MemberRow>
  {/snippet}
</ChatMemberSection>
{#if agentsError}<Notice class="text-panel-detail" message={agentsError} copy={false} />{/if}

{#if admins && leaving.phase !== "idle"}
  <div class="grid gap-1.5">
    {#if !admins.leaveNeedsSuccessor}
      <p class="text-panel-detail text-muted-foreground">{t("chat.organization.leaveMessage")}</p>
    {:else if successorsRead?.phase === "failed"}
      <Notice class="text-panel-detail" message={t("collaboration.privateChat.membersFailed")} onRetry={() => projectPeople.reload(projectId)} retryLabel={t("collaboration.privateChat.retry")} />
    {:else if alone && successorsRead?.phase !== "loaded"}
      <LoaderCircle size={14} class="animate-spin text-muted-foreground" aria-label={t("common.loading")} />
    {:else if nextAdmins.length === 0}
      <p class="text-panel-detail text-muted-foreground">{t("chat.organization.noNextAdmin")}</p>
    {:else}
      <span class="text-panel-detail font-medium text-muted-foreground">{t("chat.organization.nextAdmin")}</span>
      <Select
        inline
        class="w-full"
        value={pickedSuccessor ?? ""}
        options={nextAdmins.map((person) => ({ value: person.personKey, label: person.name ?? unknownPersonName }))}
        ariaLabel={t("chat.organization.nextAdmin")}
        disabled={leaveBusy}
        onChange={(value) => { if (leaving.phase === "picking") leaving = { ...leaving, successorKey: value }; }}
      />
      <p class="text-panel-detail text-muted-foreground">{alone ? t("chat.organization.addNextAdminHint") : t("chat.organization.nextAdminHint")}</p>
    {/if}
    <div class="flex flex-wrap justify-end gap-2">
      {#if alone}
        <button type="button" class="chat-secondary-button mr-auto" disabled={leaveBusy} onclick={() => void deleteChannel()}>{#if leaving.phase === "deleting"}<LoaderCircle size={14} class="animate-spin" />{/if}{t("chat.organization.deleteChannel")}</button>
      {/if}
      <button type="button" class="chat-secondary-button" disabled={leaveBusy} onclick={() => { leaving = { phase: "idle" }; }}>{t("common.cancel")}</button>
      <button type="button" class="chat-secondary-button" disabled={leaveBusy || (admins.leaveNeedsSuccessor && pickedSuccessor === null)} onclick={() => void leave()}>{#if leaving.phase === "running"}<LoaderCircle size={14} class="animate-spin" />{/if}{t("chat.organization.leaveChannel")}</button>
    </div>
  </div>
{/if}
{#if peopleError}<Notice class="text-panel-detail" message={peopleError} copy={false} />{/if}
<SharePlaceNotice {share} place={{ kind: "stop" }} />

{#if (admins !== null && desktopActions && leaving.phase === "idle") || canStopSharing}
  <div class="-mx-2 flex flex-wrap">
    {#if admins !== null && desktopActions && leaving.phase === "idle"}
      <button type="button" class="row-text-action" disabled={sharing.blocked} data-leave-channel onclick={startLeave}>{t("chat.organization.leaveChannel")}</button>
    {/if}
    {#if canStopSharing}
      <button type="button" class="row-text-action" aria-busy={share.isPending({ kind: "stop" })} disabled={sharing.blocked} data-stop-sharing onclick={share.stopSharing}>{t("collaboration.share.stop.action")}</button>
    {/if}
  </div>
{/if}

{#if picker === "people" && share.view !== null}
  <ParticipantPicker
    anchor={addPeopleButton}
    title={t("chat.organization.addPeople")}
    memberContactKeys={listedPersonKeys(share.view)}
    onConfirm={invite}
    onClose={() => { picker = null; }}
  />
{:else if picker === "agents"}
  <ParticipantPicker
    anchor={addAgentsButton}
    title={t("chat.organization.addAgents")}
    agents={offeredAgents}
    {memberAgentIds}
    includeContacts={false}
    includeAgents
    onConfirm={addAgents}
    onClose={() => { picker = null; }}
    {onNewAgent}
  />
{/if}

<style>
  .member-icon-button { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: 0.375rem; color: var(--muted-foreground); }
  .member-icon-button:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .member-icon-button:disabled { opacity: 0.45; }
  @media (pointer: coarse) { .member-icon-button { width: 2.5rem; height: 2.5rem; } }
</style>
