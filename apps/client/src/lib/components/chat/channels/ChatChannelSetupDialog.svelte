<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { cn } from "$lib/utils";
  import Hash from "@lucide/svelte/icons/hash";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import Bot from "@lucide/svelte/icons/bot";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import X from "@lucide/svelte/icons/x";
  import * as chatApi from "$lib/api/chat";
  import type { ChatChannelRead, ChatChannelMembershipRemovalPreview } from "$lib/chat/contracts";
  import type { ChatSidebarSection } from "$lib/chat/channel-sections";
  import { MAX_CHANNEL_NAME_LENGTH, applyChannelNameDraft, channelName, channelNameTaken } from "$lib/chat/channel-name";
  import { agentLabel } from "$lib/chat/agents/agent-model";
  import { agentsInSettingsOrder } from "$lib/chat/agents/agent-order";
  import { agentNeedsSetupHere } from "$lib/chat/agents/agent-setup";
  import { peopleInTierOrder, projectMemberTier, type PersonTier, type TieredPerson } from "$lib/chat/channel-people";
  import { summarizeChannelMembers } from "$lib/chat/agents/channel-members";
  import ChatParticipantAvatar from "$lib/components/chat/identity/ChatParticipantAvatar.svelte";
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import type { ParticipantSelection, PickablePeopleRead, PickablePerson } from "$lib/components/contacts/model";
  import ParticipantPicker from "$lib/components/contacts/ParticipantPicker.svelte";
  import { ownRowName } from "$lib/contacts/names";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import MemberRoleChip from "$lib/components/contacts/MemberRoleChip.svelte";
  import MemberRoleSelect from "$lib/components/contacts/MemberRoleSelect.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { useChatPaneEvents } from "$lib/chat/pane-events";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { CollaborationError, MAX_PRIVATE_START_MEMBERS, leavePrivateChannel, removeMember as removeScopeMember, setChannelAdmin, startPrivateChannel, stopSharingScope, type ChannelPerson } from "$lib/api/collaboration";
  import { adminCandidates, channelAdminView, type ChannelPersonRow } from "$lib/chat/channel-admins";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { getProjectRoster } from "$lib/stores/project-roster.svelte";
  import { activeConfirmation, requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { getChannelAccess } from "$lib/stores/channel-access.svelte";
  import { createPrivateChannel } from "$lib/api/private-channels";
  import { privateCandidates, type PrivateSetupReport } from "$lib/chat/private-conversations";
  import Loading from "$lib/components/ui/Loading.svelte";
  import ChatMemberSection from "./ChatMemberSection.svelte";
  import ChatPrivateChannelOption from "./ChatPrivateChannelOption.svelte";
  import { CHAT_OPEN_MEMBERS_EVENT, type ChatOpenMembersDetail } from "./members-panel-events";

  let {
    channel = null,
    sections,
    initialSectionId = null,
    onSaved,
    onCancel,
  }: {
    channel?: ChatChannelRead | null;
    sections: ChatSidebarSection[];
    initialSectionId?: string | null;
    /** Reports the saved channel, with who a new private channel's setup left out. */
    onSaved: (channel: ChatChannelRead, sectionId: string | null, setup: PrivateSetupReport | null) => void;
    onCancel: () => void;
  } = $props();

  const MEMBER_AVATAR_SIZE = 26;

  const chat = useChat();
  const paneEvents = useChatPaneEvents();
  const preferences = getPreferences();
  const projects = useProjects();
  const settingsLauncher = getSettingsLauncher();
  const localization = getLocalization();
  const { t } = localization;
  const currentChannel = untrack(() => channel);
  const projectId = $derived(currentChannel?.projectId ?? projects.selectedProjectId ?? "");
  const sectionOptions = $derived([
    { value: "", label: t("chat.channels.defaultSection") },
    ...sections.map((section) => ({ value: section.id, label: section.name })),
  ]);
  const currentMembers = summarizeChannelMembers(currentChannel?.memberships ?? []);
  const currentAgentIds = currentMembers.agentIds;

  let dialog = $state<HTMLDivElement | null>(null);
  let addPeopleButton = $state<HTMLButtonElement | null>(null);
  let addAgentsButton = $state<HTMLButtonElement | null>(null);
  let nameInput = $state<HTMLInputElement | null>(null);
  /** Bumped to replay the flash on the Name area, which re-creates it so the animation restarts. */
  let nameFlash = $state(0);
  let name = $state(currentChannel?.name ?? "");
  let topic = $state(currentChannel?.topic ?? "");
  let sectionId = $state(untrack(() => initialSectionId ?? ""));
  let selectedAgentIds = $state<ReadonlySet<string>>(new Set(currentAgentIds));
  /** The picker the People or Agents section opened, if any. */
  let picker = $state<"people" | "agents" | null>(null);
  let saving = $state(false);
  let error = $state<string | null>(null);
  let removal = $state<{ agentId: string; preview: ChatChannelMembershipRemovalPreview } | null>(null);
  let removalBusy = $state(false);
  let privateChannel = $state(false);
  /** The channel this dialog already created, so a retry after a later step failed never creates it twice. */
  let createdChannel = $state.raw<ChatChannelRead | null>(null);
  /** The name the channel saves as, and whether another channel of the project holds it. */
  const savedName = $derived(channelName(name));
  const nameTaken = $derived(channelNameTaken(chat.activeChannels, projectId, name, (currentChannel ?? createdChannel)?.id ?? null));
  /** Who the private channel this dialog created left out, reported with the saved channel. */
  let createdSetup = $state.raw<PrivateSetupReport | null>(null);
  /** The people a new private channel admits, as picked. */
  let privateMembers = $state.raw<readonly PickablePerson[]>([]);
  /**
   * Whether one of the person's enrolled computers creates the private channel, so saving records the request and closes;
   * agents join once the channel arrives.
   */
  let privateViaEnrolledDesktop = $state(false);
  const startsElsewhere = $derived(!currentChannel && privateChannel && privateViaEnrolledDesktop);

  const channelAccess = getChannelAccess();
  /** The people and admins of an existing private channel, null for any other channel or before its access is read. */
  const admins = $derived.by(() => {
    if (!currentChannel) return null;
    const read = channelAccess.read(currentChannel.id);
    const access = read.phase === "loaded" ? read.access
      : read.phase === "loading" && read.previous?.kind === "access" ? read.previous.access
      : null;
    return access ? channelAdminView(access) : null;
  });
  /**
   * The leave in progress: picking the next admin, with whether a delete already stopped sharing the channel, or the
   * leave or delete request running.
   */
  let leaving = $state<
    { phase: "idle" } | { phase: "picking"; successorKey: string | null; stopped: boolean } | { phase: "running" } | { phase: "deleting" }
  >({ phase: "idle" });
  let peopleBusy = $state(false);

  const projectPeople = getProjectPeople();
  const projectRoster = getProjectRoster();
  const contacts = getContacts();
  /** Whether the viewer is the last admin and nobody else is in the channel, so the next admin comes from the project. */
  const alone = $derived(admins !== null && admins.leaveNeedsSuccessor && admins.people.length === 0);
  const projectPeopleRead = $derived(alone && leaving.phase !== "idle" ? projectPeople.read(projectId) : null);
  /** The people the viewer may name as the next admin: the channel's people, or project members outside it when alone. */
  const nextAdmins = $derived.by((): ChannelPerson[] => {
    if (!admins?.leaveNeedsSuccessor) return [];
    if (!alone) return admins.successors.map(({ personKey, name }) => ({ personKey, name }));
    if (projectPeopleRead?.phase !== "loaded") return [];
    const blocked = new Set(contacts.blocked.map((contact) => contact.publicKey));
    return adminCandidates(projectPeopleRead.access.members, new Set(admins.people.map((person) => person.personKey)), blocked);
  });
  const pickedSuccessor = $derived(leaving.phase === "picking" ? (leaving.successorKey ?? nextAdmins[0]?.personKey ?? null) : null);
  const leaveBusy = $derived(leaving.phase === "running" || leaving.phase === "deleting");

  $effect(() => {
    if (currentChannel) channelAccess.ensure(currentChannel.id);
  });

  const compareNames = $derived(new Intl.Collator(localization.locale, { sensitivity: "base" }).compare);
  /** Every agent in the order Settings > Agents > Providers lists them, for the picker and the Agents section. */
  const orderedAgents = $derived(agentsInSettingsOrder(
    chat.agents,
    chat.settings?.providerFamilies ?? [],
    chat.settings?.providerInstances ?? [],
    Date.now(),
    compareNames,
  ));
  const memberAgents = $derived(orderedAgents.filter((agent) => selectedAgentIds.has(agent.participant.id)));
  /** The agents the picker offers: those on the project's roster, none until the roster is read. */
  const offeredAgents = $derived.by(() => {
    const ids = projectId ? projectRoster.offeredIds(projectId) : null;
    return ids === null ? [] : orderedAgents.filter((agent) => ids.has(agent.participant.id));
  });

  $effect(() => {
    if (picker === "agents" && projectId) projectRoster.refresh(projectId);
  });

  /** Whether the channel admits only its own people: an existing private or held channel, or a new one made private. */
  const isPrivate = $derived(currentChannel ? currentChannel.audience !== "project" : privateChannel);
  /** Whether the People section reads the project's members: every channel open to the project, and a new private one picking its people. */
  const readsProjectPeople = $derived(Boolean(projectId) && (!isPrivate || !currentChannel));
  const projectMembersRead = $derived(readsProjectPeople ? projectPeople.read(projectId) : null);
  const projectMembers = $derived.by(() => {
    const read = projectMembersRead;
    if (read?.phase === "loaded") return read.access.members;
    if (read?.phase === "loading" && read.previous?.kind === "access") return read.previous.access.members;
    return null;
  });
  const blockedKeys = $derived(new Set(contacts.blocked.map((contact) => contact.publicKey)));
  const unknownPersonName = $derived(t("chat.organization.unknownPerson"));

  $effect(() => {
    if (!readsProjectPeople) return;
    projectPeople.ensure(projectId);
  });

  /** One row of the People section, ordered by tier and name. */
  type PeopleRow = TieredPerson & (
    | { kind: "self" }
    | { kind: "project"; hue: number }
    | { kind: "channel"; person: ChannelPersonRow }
    | { kind: "picked"; person: PickablePerson }
  );

  /** The reader's own row: their profile name marked as theirs, or the localized "You" without one. */
  function selfRow(tier: PersonTier): PeopleRow {
    return {
      kind: "self",
      tier,
      isSelf: true,
      personKey: contacts.identity?.publicKey ?? "",
      name: ownRowName(preferences.profileDisplayName, { suffix: t("chat.organization.youSuffix"), alone: t("contacts.you") }),
    };
  }

  /** The People section's read: its rows, or why it has none yet. */
  const peopleSection = $derived.by((): { phase: "loading" } | { phase: "failed"; retry: () => void } | { phase: "loaded"; rows: PeopleRow[] } => {
    if (currentChannel && isPrivate) {
      const read = channelAccess.read(currentChannel.id);
      const settled = read.phase === "loaded" || (read.phase === "loading" && read.previous?.kind === "access");
      if (read.phase === "failed") return { phase: "failed", retry: () => channelAccess.reload(currentChannel.id) };
      if (!settled) return { phase: "loading" };
      if (!admins) return { phase: "loaded", rows: [selfRow("administrator")] };
      const people = admins.people.map((person): PeopleRow => ({
        kind: "channel",
        person,
        tier: person.admin ? "administrator" : "member",
        isSelf: false,
        personKey: person.personKey,
        name: personName(person),
      }));
      return { phase: "loaded", rows: peopleInTierOrder([selfRow(admins.viewerIsAdmin ? "administrator" : "member"), ...people], compareNames) };
    }
    if (isPrivate) {
      const picked = privateMembers.map((person): PeopleRow => ({ kind: "picked", person, tier: "member", isSelf: false, personKey: person.personKey, name: person.name }));
      return { phase: "loaded", rows: peopleInTierOrder([selfRow("administrator"), ...picked], compareNames) };
    }
    const read = projectMembersRead;
    if (read === null || read.phase === "idle") return { phase: "loaded", rows: [selfRow("owner")] };
    if (read.phase === "failed") return { phase: "failed", retry: () => void projectPeople.reload(projectId) };
    if (projectMembers === null) return { phase: "loading" };
    const active = projectMembers.filter((member) => member.status === "active");
    const self = active.find((member) => member.isSelf);
    const others = active.filter((member) => !member.isSelf).map((member): PeopleRow => ({
      kind: "project",
      hue: member.hue,
      tier: projectMemberTier(member),
      isSelf: false,
      personKey: member.personKey,
      name: member.name ?? unknownPersonName,
    }));
    return { phase: "loaded", rows: peopleInTierOrder([selfRow(self ? projectMemberTier(self) : "owner"), ...others], compareNames) };
  });

  /** Who a new private channel may admit, for the people picker. */
  const pickablePeople = $derived.by((): PickablePeopleRead => {
    const read = projectMembersRead;
    if (read?.phase === "failed") return { phase: "failed", retry: () => void projectPeople.reload(projectId) };
    if (projectMembers === null) return { phase: "loading" };
    return { phase: "loaded", people: privateCandidates(projectMembers, unknownPersonName, localization.locale, blockedKeys) };
  });
  const pickedKeys = $derived(new Set(privateMembers.map((person) => person.personKey)));

  /** Whether Add people opens the picker, or why it cannot: only a new private channel picks its people. */
  const addPeopleBlock = $derived.by((): string | null => {
    if (!isPrivate) return t("chat.organization.everyoneInChannel");
    if (currentChannel) return t("chat.organization.privatePeopleFixed");
    return null;
  });

  function tierLabel(tier: PersonTier): string | null {
    if (tier === "owner") return t("contacts.role.owner");
    return tier === "administrator" ? t("contacts.role.administrator") : null;
  }

  function addPeople({ people }: ParticipantSelection): void {
    const known = new Set(privateMembers.map((person) => person.personKey));
    const added = people.filter((person) => !known.has(person.personKey));
    privateMembers = [...privateMembers, ...added];
    picker = null;
  }

  function dropPerson(personKey: string): void {
    privateMembers = privateMembers.filter((person) => person.personKey !== personKey);
  }
  const removalParticipant = $derived.by(() => {
    const pending = removal;
    if (!pending) return null;
    return chat.agents.find((agent) => agent.participant.id === pending.agentId)?.participant ?? null;
  });

  /**
   * Closes the dialog unless a save is running. A save reports back to the parent when it finishes, and that report
   * would otherwise land on whatever dialog the parent opened after this one closed.
   *
   * @returns Whether the dialog closed.
   */
  function dismiss(): boolean {
    if (saving) return false;
    onCancel();
    return true;
  }

  function addAgents({ agents }: ParticipantSelection): void {
    selectedAgentIds = new Set([...selectedAgentIds, ...agents.map((agent) => agent.participant.id)]);
    picker = null;
  }

  /**
   * Agents come from installed providers, so a new one starts in Settings > Agents. Settings covers the dialog,
   * so it closes now and comes back for the same channel once Settings is gone.
   */
  function setUpProvider(): void {
    const channelId = currentChannel?.id;
    if (!dismiss()) return;
    settingsLauncher.open("agents", {
      onClosed: () => {
        if (channelId) paneEvents.dispatchEvent(new CustomEvent("ganbaru:chat-edit-channel", { detail: { channelId } }));
        else paneEvents.dispatchEvent(new Event("ganbaru:chat-new-channel"));
      },
    });
  }

  function dropMember(agentId: string): void {
    const next = new Set(selectedAgentIds);
    next.delete(agentId);
    selectedAgentIds = next;
  }

  async function removeMember(agentId: string): Promise<void> {
    if (!currentChannel || !currentAgentIds.has(agentId)) {
      dropMember(agentId);
      return;
    }
    if (removalBusy) return;
    removalBusy = true;
    error = null;
    try {
      const preview = await chatApi.previewChatChannelMembershipRemoval({ agentId, channelId: currentChannel.id });
      if (preview.willRevokeActiveWork) removal = { agentId, preview };
      else dropMember(agentId);
    } catch (cause: unknown) {
      error = chatErrorMessage(cause, t("chatErrors.actions.membersAction"));
    } finally {
      removalBusy = false;
    }
  }

  /** Agent access, instructions, and models live in the channel's details, so this opens them for the channel. */
  function openAgentSettings(channelId: string): void {
    paneEvents.dispatchEvent(new CustomEvent(CHAT_OPEN_MEMBERS_EVENT, {
      detail: { channelId, addMembers: false } satisfies ChatOpenMembersDetail,
    }));
  }

  function configureMember(): void {
    const channelId = currentChannel?.id;
    if (!dismiss()) return;
    if (channelId) openAgentSettings(channelId);
  }

  /** Adds and removes the agents this dialog changed, and reports whether any were added. */
  async function applyAgentChanges(channelId: string): Promise<boolean> {
    const added = [...selectedAgentIds].filter((agentId) => !currentAgentIds.has(agentId));
    const removed = [...currentAgentIds].filter((agentId) => !selectedAgentIds.has(agentId));
    for (const agentId of removed) await chatApi.removeChatChannelAgent({ channelId, agentId });
    for (const agentId of added) await chatApi.addChatChannelAgent({ channelId, agentId });
    if (added.length > 0 || removed.length > 0) await chat.channelAgentsChanged(channelId);
    return added.length > 0;
  }

  /**
   * Creates the channel, private when the person chose so. A private channel's people who were not added show in the
   * rail, where finishing its setup retries them.
   */
  async function createNewChannel(): Promise<ChatChannelRead> {
    if (!privateChannel) return chat.createChannel({ id: `channel:${crypto.randomUUID()}`, projectId, name: savedName, topic });
    const created = await createPrivateChannel(projectId, savedName, topic, privateMembers.map((person) => person.personKey));
    createdSetup = { conversationId: created.conversationId, notAdded: created.notAdded, stopped: created.stopped };
    await chat.adoptCreatedChannel(created.channel);
    return created.channel;
  }

  /** Flashes the Name area and moves focus into it, when saving waits for a name the channel can take. */
  async function pointAtName(): Promise<void> {
    nameFlash += 1;
    await tick();
    nameInput?.focus();
  }

  async function save(): Promise<void> {
    if (!projectId || saving) return;
    if (!savedName || nameTaken) {
      await pointAtName();
      return;
    }
    saving = true;
    error = null;
    try {
      if (startsElsewhere) {
        await startPrivateChannel(projectId, savedName, topic, privateMembers.map((person) => person.personKey));
        onCancel();
        return;
      }
      let saved = currentChannel
        ? await chat.updateChannelDetails(currentChannel, savedName, topic)
        : (createdChannel ?? await createNewChannel());
      createdChannel = currentChannel ? null : saved;
      const addedAgents = await applyAgentChanges(saved.id);
      saved = chat.activeChannels.find((entry) => entry.id === saved.id) ?? saved;
      onSaved(saved, sectionId || null, currentChannel ? null : createdSetup);
      if (addedAgents) openAgentSettings(saved.id);
    } catch (cause: unknown) {
      error = cause instanceof CollaborationError
        ? t(`collaboration.share.error.${cause.code}`)
        : chatErrorMessage(cause, t("chatErrors.actions.channelAction"));
    } finally {
      saving = false;
    }
  }

  function personName(person: ChannelPersonRow): string {
    return person.name ?? t("chat.organization.unknownPerson");
  }

  /** The localized message of a failed people change. */
  function peopleError(cause: unknown): string {
    return cause instanceof CollaborationError
      ? t(`collaboration.share.error.${cause.code}`)
      : chatErrorMessage(cause, t("chatErrors.actions.membersAction"));
  }

  async function changeAdmin(person: ChannelPersonRow, admin: boolean): Promise<void> {
    if (!currentChannel || peopleBusy || person.admin === admin) return;
    peopleBusy = true;
    error = null;
    try {
      await setChannelAdmin(currentChannel.id, person.personKey, admin);
    } catch (cause: unknown) {
      error = peopleError(cause);
    } finally {
      peopleBusy = false;
    }
  }

  async function removePerson(person: ChannelPersonRow): Promise<void> {
    const channelId = currentChannel?.id;
    if (!channelId || peopleBusy) return;
    const name = personName(person);
    const confirmed = await requestConfirmation({
      title: t("chat.organization.removePersonTitle", name),
      message: t("chat.organization.removePersonMessage"),
      confirmLabel: t("collaboration.share.row.remove"),
      danger: true,
    });
    if (!confirmed || peopleBusy) return;
    peopleBusy = true;
    error = null;
    try {
      await removeScopeMember({ kind: "chat_channel", rootKey: channelId }, person.personKey);
    } catch (cause: unknown) {
      error = peopleError(cause);
    } finally {
      peopleBusy = false;
    }
  }

  /** Opens the leave step: the last admin picks the next one there, and anyone else confirms. */
  function startLeave(): void {
    if (!admins || leaving.phase !== "idle") return;
    if (alone) projectPeople.ensure(projectId);
    leaving = { phase: "picking", successorKey: null, stopped: false };
  }

  async function leave(): Promise<void> {
    const channelId = currentChannel?.id;
    const current = leaving;
    const successorKey = pickedSuccessor;
    if (!channelId || !admins || current.phase !== "picking") return;
    if (admins.leaveNeedsSuccessor && successorKey === null) return;
    leaving = { phase: "running" };
    error = null;
    try {
      await leavePrivateChannel(channelId, admins.leaveNeedsSuccessor ? successorKey : null);
      leaving = { phase: "idle" };
      onCancel();
    } catch (cause: unknown) {
      error = peopleError(cause);
      leaving = current;
    }
  }

  /** Deletes a channel nobody else is in once confirmed: it stops being shared and moves to the archive. */
  async function deleteChannel(): Promise<void> {
    const target = currentChannel;
    if (!target || leaving.phase !== "picking") return;
    const confirmed = await requestConfirmation({
      title: t("chat.organization.deleteChannelTitle", target.name),
      message: t("chat.organization.deleteChannelMessage"),
      confirmLabel: t("chat.organization.deleteChannel"),
      danger: true,
    });
    const current = leaving;
    if (!confirmed || current.phase !== "picking") return;
    leaving = { phase: "deleting" };
    error = null;
    let stopped = current.stopped;
    try {
      if (!stopped) {
        await stopSharingScope({ kind: "chat_channel", rootKey: target.id });
        stopped = true;
      }
      await chat.archiveChannel(target);
      leaving = { phase: "idle" };
      onCancel();
    } catch (cause: unknown) {
      error = peopleError(cause);
      leaving = { ...current, stopped };
    }
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (removal || activeConfirmation() !== null) return;
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (event.key !== "Escape" || dialog?.querySelector("[data-app-floating-surface]")) return;
    event.preventDefault();
    dismiss();
  }

  onMount(() => {
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, nameInput?.disabled ? null : nameInput);
    });
    return () => {
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

{#snippet peopleStatus()}
  {#if peopleSection.phase === "failed"}
    <Notice class="text-panel-detail" message={t("collaboration.privateChat.membersFailed")} onRetry={peopleSection.retry} retryLabel={t("collaboration.privateChat.retry")} />
  {:else}
    <Loading layout="rows" rows={2} label={t("contacts.picker.loadingPeople")} />
  {/if}
{/snippet}

{#snippet personRow(entry: PeopleRow)}
  {@const roleLabel = tierLabel(entry.tier)}
  <MemberRow name={entry.name}>
    {#snippet avatar()}
      {#if entry.kind === "self"}<LocalPersonAvatar size={MEMBER_AVATAR_SIZE} />
      {:else if entry.kind === "project"}<SharePersonAvatar personKey={entry.personKey} name={entry.name} hue={entry.hue} size={MEMBER_AVATAR_SIZE} />
      {:else}<SharePersonAvatar personKey={entry.personKey} name={entry.name} hue={entry.person.hue} size={MEMBER_AVATAR_SIZE} />{/if}
    {/snippet}
    {#snippet trailing()}
      {#if entry.kind === "channel" && entry.person.canChangeAdmin}
        {@const person = entry.person}
        <MemberRoleSelect ariaLabel={t("contacts.role.label")} roles={["administrator", "member"]} value={person.admin ? "administrator" : "member"} onChange={(role) => void changeAdmin(person, role === "administrator")} />
      {:else if roleLabel}
        <MemberRoleChip label={roleLabel} />
      {/if}
      {#if entry.kind === "channel" && entry.person.canRemove}
        {@const person = entry.person}
        <button type="button" class="dialog-icon-button" aria-label={t("chat.organization.removePerson", entry.name)} disabled={peopleBusy} onclick={() => void removePerson(person)}><X size={14} /></button>
      {:else if entry.kind === "picked"}
        <button type="button" class="dialog-icon-button" aria-label={t("chat.organization.removePerson", entry.name)} disabled={saving || createdChannel !== null} onclick={() => dropPerson(entry.personKey)}><X size={14} /></button>
      {/if}
    {/snippet}
  </MemberRow>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="fixed inset-0 z-90 flex items-center justify-center p-4" onclick={dismiss}>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="channel-dialog surface-dialog relative z-10 flex max-h-full w-full max-w-md flex-col outline-none"
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-labelledby="channel-dialog-title"
    tabindex="-1"
    data-floating-root
    onclick={(event) => event.stopPropagation()}
  >
  <form class="contents" onsubmit={(event) => { event.preventDefault(); void save(); }}>
    <header class="flex items-center justify-between gap-3 px-5 pt-4 pb-1">
      <h2 id="channel-dialog-title" class="truncate text-[1rem] font-semibold">{currentChannel ? `#${currentChannel.name}` : t("chat.channels.createTitle")}</h2>
      <button type="button" class="dialog-icon-button" aria-label={t("common.close")} disabled={saving} onclick={dismiss}><X size={16} /></button>
    </header>

    <div class="dialog-body flex min-h-0 flex-col gap-4 overflow-y-auto px-5 py-3 text-panel">
      {#key nameFlash}
        <label class={cn("-mx-1.5 -my-1 grid gap-1.5 rounded-md px-1.5 py-1", nameFlash > 0 && "attention-flash")} data-channel-name-area>
          <span class="field-label">{t("chat.channels.name")}<span class="ml-0.5 text-destructive" aria-hidden="true">*</span></span>
          <div class="field flex items-center gap-1 pl-2.5"><Hash size={14} class="shrink-0 text-muted-foreground" /><input bind:this={nameInput} class="field-bare min-w-0 flex-1" value={name} oninput={(event) => { name = applyChannelNameDraft(event.currentTarget); }} placeholder={t("chat.channels.namePlaceholder")} maxlength={MAX_CHANNEL_NAME_LENGTH} aria-required="true" disabled={currentChannel?.isDefault} aria-invalid={nameTaken ? "true" : undefined} aria-describedby={nameTaken ? "channel-name-taken" : undefined} /></div>
          {#if nameTaken}<span id="channel-name-taken" class="text-panel-detail text-destructive" role="alert">{t("chat.channels.nameTaken")}</span>{/if}
        </label>
      {/key}
      <label class="grid gap-1.5">
        <span class="field-label">{t("chat.channels.topic")}</span>
        <input class="field" bind:value={topic} maxlength="250" placeholder={t("chat.channels.topicPlaceholder")} />
      </label>
      {#if sections.length > 0}
        <div class="grid gap-1.5">
          <span class="field-label">{t("chat.channels.section")}</span>
          <Select inline class="w-full" value={sectionId} options={sectionOptions} ariaLabel={t("chat.channels.section")} onChange={(value) => { sectionId = value; }} />
        </div>
      {/if}
      {#if !currentChannel && projectId}
        <ChatPrivateChannelOption {projectId} bind:enabled={privateChannel} bind:viaEnrolledDesktop={privateViaEnrolledDesktop} disabled={saving || createdChannel !== null} />
      {/if}

      <ChatMemberSection
        heading={t("chat.organization.people")}
        rows={peopleSection.phase === "loaded" ? peopleSection.rows : []}
        key={(row) => `${row.kind}:${row.personKey}`}
        rowName={(row) => row.name}
        others={(count) => t("chat.organization.otherMembers", count)}
        avatarSize={MEMBER_AVATAR_SIZE}
        status={peopleSection.phase === "loaded" ? null : peopleStatus}
      >
        {#snippet action()}
          {#if addPeopleBlock === null}
            <button bind:this={addPeopleButton} type="button" class="member-add-button" aria-haspopup="dialog" aria-expanded={picker === "people"} disabled={saving || createdChannel !== null} data-add-people onclick={() => { picker = "people"; }}><UserRoundPlus size={13} />{t("chat.organization.addPeople")}</button>
          {:else}
            <button type="button" class="member-add-button control-unavailable" aria-disabled="true" data-app-tooltip={addPeopleBlock} data-add-people><UserRoundPlus size={13} />{t("chat.organization.addPeople")}</button>
          {/if}
        {/snippet}
        {#snippet row(entry)}
          {@render personRow(entry)}
        {/snippet}
      </ChatMemberSection>
      {#if admins?.frozen}<p class="text-panel-detail text-muted-foreground">{t("chat.organization.channelFrozen")}</p>{/if}

      {#if !startsElsewhere}
        <ChatMemberSection
          heading={t("chat.organization.agents")}
          rows={memberAgents}
          key={(agent) => agent.participant.id}
          rowName={(agent) => agentLabel(t, agent.participant, chat.agentsWithoutModel)}
          others={(count) => t("chat.organization.otherAgents", count)}
          empty={t("chat.organization.noAgentsInChannel")}
          avatarSize={MEMBER_AVATAR_SIZE}
        >
          {#snippet action()}
            <button bind:this={addAgentsButton} type="button" class="member-add-button" aria-haspopup="dialog" aria-expanded={picker === "agents"} data-add-agents onclick={() => { picker = "agents"; }}><Bot size={13} />{t("chat.organization.addAgents")}</button>
          {/snippet}
          {#snippet row(agent)}
            <MemberRow name={agentLabel(t, agent.participant, chat.agentsWithoutModel)} detail={agentNeedsSetupHere(agent.configurationState) ? t("chat.organization.needsSetup") : null}>
              {#snippet avatar()}<ChatParticipantAvatar participant={agent.participant} {agent} size={MEMBER_AVATAR_SIZE} />{/snippet}
              {#snippet trailing()}
                {#if currentAgentIds.has(agent.participant.id)}
                  <button type="button" class="dialog-icon-button" aria-label={t("chat.organization.accessSettings", agent.participant.displayName)} onclick={configureMember}><Settings2 size={14} /></button>
                {/if}
                <button type="button" class="dialog-icon-button" aria-label={t("chat.organization.removeAgent", agent.participant.displayName)} disabled={removalBusy} onclick={() => void removeMember(agent.participant.id)}><X size={14} /></button>
              {/snippet}
            </MemberRow>
          {/snippet}
        </ChatMemberSection>
      {/if}

      {#if admins && leaving.phase !== "idle"}
        <div class="grid gap-1.5">
          {#if !admins.leaveNeedsSuccessor}
            <p class="text-panel-detail text-muted-foreground">{t("chat.organization.leaveMessage")}</p>
          {:else if projectPeopleRead?.phase === "failed"}
            <Notice class="text-panel-detail" message={t("collaboration.privateChat.membersFailed")} onRetry={() => projectPeople.reload(projectId)} retryLabel={t("collaboration.privateChat.retry")} />
          {:else if alone && projectPeopleRead?.phase !== "loaded"}
            <LoaderCircle size={14} class="animate-spin text-muted-foreground" aria-label={t("common.loading")} />
          {:else if nextAdmins.length === 0}
            <p class="text-panel-detail text-muted-foreground">{t("chat.organization.noNextAdmin")}</p>
          {:else}
            <span class="field-label">{t("chat.organization.nextAdmin")}</span>
            <Select
              inline
              class="w-full"
              value={pickedSuccessor ?? ""}
              options={nextAdmins.map((person) => ({ value: person.personKey, label: person.name ?? t("chat.organization.unknownPerson") }))}
              ariaLabel={t("chat.organization.nextAdmin")}
              disabled={leaveBusy}
              onChange={(value) => { if (leaving.phase === "picking") leaving = { ...leaving, successorKey: value }; }}
            />
            <p class="text-panel-detail text-muted-foreground">{alone ? t("chat.organization.addNextAdminHint") : t("chat.organization.nextAdminHint")}</p>
          {/if}
          <div class="flex justify-end gap-2">
            {#if alone}
              <button type="button" class="chat-secondary-button mr-auto" disabled={leaveBusy} onclick={() => void deleteChannel()}>{#if leaving.phase === "deleting"}<LoaderCircle size={14} class="animate-spin" />{/if}{t("chat.organization.deleteChannel")}</button>
            {/if}
            <button type="button" class="chat-secondary-button" disabled={leaveBusy} onclick={() => { leaving = { phase: "idle" }; }}>{t("common.cancel")}</button>
            <button
              type="button"
              class="chat-secondary-button"
              disabled={leaveBusy || (admins.leaveNeedsSuccessor && pickedSuccessor === null)}
              onclick={() => void leave()}
            >{#if leaving.phase === "running"}<LoaderCircle size={14} class="animate-spin" />{/if}{t("chat.organization.leaveChannel")}</button>
          </div>
        </div>
      {/if}

      {#if error}<Notice class="text-panel-detail" message={error} />{/if}
    </div>

    <footer class="flex justify-end gap-2 px-5 pt-2 pb-4">
      {#if admins && leaving.phase === "idle"}
        <button type="button" class="chat-secondary-button mr-auto" disabled={saving} onclick={startLeave}>{t("chat.organization.leaveChannel")}</button>
      {/if}
      <button type="button" class="chat-secondary-button" disabled={saving} onclick={dismiss}>{t("common.cancel")}</button>
      <button type="submit" class="chat-primary-button" disabled={saving}>{#if saving}<LoaderCircle size={14} class="animate-spin" />{/if}{currentChannel ? t("common.save") : t("chat.channels.create")}</button>
    </footer>
  </form>
  </div>
</div>

{#if picker === "people"}
  <ParticipantPicker
    anchor={addPeopleButton}
    title={t("chat.organization.addPeople")}
    people={pickablePeople}
    memberPersonKeys={pickedKeys}
    includeContacts={false}
    maxSelected={startsElsewhere ? Math.max(0, MAX_PRIVATE_START_MEMBERS - privateMembers.length) : null}
    onConfirm={addPeople}
    onClose={() => { picker = null; }}
  />
{:else if picker === "agents"}
  <ParticipantPicker
    anchor={addAgentsButton}
    title={t("chat.organization.addAgents")}
    agents={offeredAgents}
    memberAgentIds={selectedAgentIds}
    includeContacts={false}
    includeAgents
    onConfirm={addAgents}
    onClose={() => { picker = null; }}
    onNewAgent={setUpProvider}
  />
{/if}

{#if removal && removalParticipant}
  <ConfirmDialog
    title={t("chat.organization.removeAgentTitle", removalParticipant.displayName)}
    message={t("chat.organization.removeAgentImpact", removal.preview.activeAssignmentCount, removal.preview.activeAuthorizationCount)}
    confirmLabel={t("chat.organization.removeAgentConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => { if (removal) dropMember(removal.agentId); removal = null; }}
    onCancel={() => { removal = null; }}
  />
{/if}

<style>
  .channel-dialog { max-height: min(40rem, 100%); }
  .field-label { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; line-height: 1.4; }
  .dialog-icon-button { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: 0.375rem; color: var(--muted-foreground); }
  .dialog-icon-button:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .dialog-icon-button:disabled { opacity: 0.45; }
  .member-add-button { display: inline-flex; min-height: 1.75rem; align-items: center; gap: 0.3rem; border-radius: 0.375rem; padding-inline: 0.5rem; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; }
  .member-add-button:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .member-add-button:disabled { opacity: 0.45; }
  @media (pointer: coarse) { .dialog-icon-button { width: 2.5rem; height: 2.5rem; } .member-add-button { min-height: 2.5rem; } }
</style>
