<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { cn } from "$lib/utils";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Hash from "@lucide/svelte/icons/hash";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Bot from "@lucide/svelte/icons/bot";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import X from "@lucide/svelte/icons/x";
  import * as chatApi from "$lib/api/chat";
  import type { ChatChannelRead } from "$lib/chat/contracts";
  import type { ChatSidebarSection } from "$lib/chat/channel-sections";
  import { MAX_CHANNEL_NAME_LENGTH, applyChannelNameDraft, channelName, channelNameTaken } from "$lib/chat/channel-name";
  import { agentSetupNote } from "$lib/chat/agents/agent-model";
  import { agentsInSettingsOrder } from "$lib/chat/agents/agent-order";
  import { peopleInTierOrder, projectMemberTier, type PersonTier, type TieredPerson } from "$lib/chat/channel-people";
  import ChatAgentMarks from "$lib/components/chat/identity/ChatAgentMarks.svelte";
  import ChatParticipantAvatar from "$lib/components/chat/identity/ChatParticipantAvatar.svelte";
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import type { ParticipantSelection, PickablePeopleRead, PickablePerson } from "$lib/components/contacts/model";
  import ParticipantPicker from "$lib/components/contacts/ParticipantPicker.svelte";
  import { ownRowName } from "$lib/contacts/names";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import MemberRoleChip from "$lib/components/contacts/MemberRoleChip.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import UnavailableAction from "$lib/components/ui/UnavailableAction.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { useChatPaneEvents } from "$lib/chat/pane-events";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { CollaborationError, MAX_PRIVATE_START_MEMBERS, startPrivateChannel } from "$lib/api/collaboration";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getPrivateConversations, privateConversationsView } from "$lib/stores/private-conversations.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { getProjectRoster } from "$lib/stores/project-roster.svelte";
  import { activeConfirmation } from "$lib/components/ui/confirmation.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { createPrivateChannel } from "$lib/api/private-channels";
  import { privateCandidates, type PrivateSetupReport } from "$lib/chat/private-conversations";
  import Loading from "$lib/components/ui/Loading.svelte";
  import ChatChannelAgentSettings from "./ChatChannelAgentSettings.svelte";
  import ChatChannelMembers from "./ChatChannelMembers.svelte";
  import ChatChannelPrivacy from "./ChatChannelPrivacy.svelte";
  import ChatMemberSection from "./ChatMemberSection.svelte";
  import ChatPrivateChannelOption from "./ChatPrivateChannelOption.svelte";
  import { CHAT_OPEN_MEMBERS_EVENT, type ChatOpenMembersDetail } from "./members-panel-events";

  /**
   * The channel dialog: it creates a channel, edits an existing one, or, with `membersOnly`, shows just the people and
   * agents of an existing one. A new channel saves everything at once; an existing channel's members change in place, so
   * its Save covers only the name, topic, and section. Each view shows once its content is read, so nothing moves in
   * after it.
   */
  let {
    channel = null,
    sections = [],
    initialSectionId = null,
    membersOnly = false,
    initialPicker = null,
    onSaved = () => undefined,
    onCancel,
  }: {
    channel?: ChatChannelRead | null;
    sections?: ChatSidebarSection[];
    initialSectionId?: string | null;
    membersOnly?: boolean;
    /** Opens the agent picker of an existing channel at once. */
    initialPicker?: "agents" | null;
    /** Reports the saved channel, with who a new private channel's setup left out. */
    onSaved?: (channel: ChatChannelRead, sectionId: string | null, setup: PrivateSetupReport | null) => void;
    onCancel: () => void;
  } = $props();

  const MEMBER_AVATAR_SIZE = 26;
  /** How long a view may wait for its content before it shows with loaders in the missing places. */
  const VIEW_WAIT_LIMIT_MS = 500;

  const chat = useChat();
  const paneEvents = useChatPaneEvents();
  const preferences = getPreferences();
  const projects = useProjects();
  const contacts = getContacts();
  const projectPeople = getProjectPeople();
  const projectRoster = getProjectRoster();
  const privateConversations = getPrivateConversations();
  const settingsLauncher = getSettingsLauncher();
  const mobileBackStack = getMobileBackStack();
  const localization = getLocalization();
  const { t } = localization;
  const openedChannel = untrack(() => channel);
  /** The channel being edited as it reads now, since its members change while the dialog is open. */
  const currentChannel = $derived(openedChannel && (chat.activeChannels.find((entry) => entry.id === openedChannel.id) ?? openedChannel));
  const projectId = $derived(openedChannel?.projectId ?? projects.selectedProjectId ?? "");
  const sectionOptions = $derived([
    { value: "", label: t("chat.channels.defaultSection") },
    ...sections.map((section) => ({ value: section.id, label: section.name })),
  ]);

  let dialog = $state<HTMLDivElement | null>(null);
  let members = $state<ReturnType<typeof ChatChannelMembers> | null>(null);
  let agentSettings = $state<ReturnType<typeof ChatChannelAgentSettings> | null>(null);
  /** The channel's details and members, or the agent settings of an existing channel, which stand in for them. */
  type DialogView = "details" | "agentSettings";
  /** The view on screen, or the one that loads out of sight while `from` stays, null for a dialog not shown yet. */
  type ViewState = { phase: "opening"; from: DialogView | null; to: DialogView } | { phase: "shown"; view: DialogView };
  let view = $state.raw<ViewState>({ phase: "opening", from: null, to: "details" });
  const shownView = $derived(view.phase === "shown" ? view.view : view.from);
  const agentSettingsShown = $derived(shownView === "agentSettings");
  const agentSettingsMounted = $derived(agentSettingsShown || (view.phase === "opening" && view.to === "agentSettings"));
  let addPeopleButton = $state<HTMLButtonElement | null>(null);
  let addAgentsButton = $state<HTMLButtonElement | null>(null);
  let nameInput = $state<HTMLInputElement | null>(null);
  /** Bumped to replay the flash on the Name area, which re-creates it so the animation restarts. */
  let nameFlash = $state(0);
  let name = $state(openedChannel?.name ?? "");
  let topic = $state(openedChannel?.topic ?? "");
  let sectionId = $state(untrack(() => initialSectionId ?? ""));
  /** The agents a new channel starts with, as picked. */
  let selectedAgentIds = $state<ReadonlySet<string>>(new Set());
  /** The picker the People or Agents section of a new channel opened, if any. */
  let picker = $state<"people" | "agents" | null>(null);
  let saving = $state(false);
  let error = $state<string | null>(null);
  let privateChannel = $state(false);
  /** The channel this dialog already created, so a retry after a later step failed never creates it twice. */
  let createdChannel = $state.raw<ChatChannelRead | null>(null);
  /** The name the channel saves as, and whether another channel of the project holds it. */
  const savedName = $derived(channelName(name));
  const nameTaken = $derived(channelNameTaken(chat.activeChannels, projectId, name, (openedChannel ?? createdChannel)?.id ?? null));
  /** Who the private channel this dialog created left out, reported with the saved channel. */
  let createdSetup = $state.raw<PrivateSetupReport | null>(null);
  /** The people a new private channel admits, as picked. */
  let privateMembers = $state.raw<readonly PickablePerson[]>([]);
  /**
   * Whether one of the person's enrolled computers creates the private channel, so saving records the request and closes;
   * agents join once the channel arrives.
   */
  let privateViaEnrolledDesktop = $state(false);
  const startsElsewhere = $derived(!openedChannel && privateChannel && privateViaEnrolledDesktop);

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

  const readsProjectPeople = $derived(Boolean(projectId) && !openedChannel);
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

  /** One row of a new channel's People section, ordered by tier and name. */
  type PeopleRow = TieredPerson & (
    | { kind: "self" }
    | { kind: "project"; hue: number }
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
    if (privateChannel) {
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

  /** Whether the reads behind the details view have an answer or an error to show. */
  const detailsComplete = $derived.by(() => {
    if (openedChannel) return members?.isComplete() ?? false;
    if (!projectId) return true;
    const privateRead = privateConversations.read(projectId);
    return peopleSection.phase !== "loading" && projectMembersRead?.phase !== "idle"
      && (privateRead.phase === "failed" || privateConversationsView(privateRead) !== null);
  });
  const openingComplete = $derived(
    view.phase === "opening" && (view.to === "details" ? detailsComplete : (agentSettings?.isComplete() ?? false)),
  );

  /** Shows the view that was loading, unless another step replaced it meanwhile. */
  function show(opening: ViewState): void {
    if (view !== opening || opening.phase !== "opening") return;
    view = { phase: "shown", view: opening.to };
    if (opening.from === null && initialPicker === "agents") members?.openAgentPicker();
  }

  $effect(() => {
    const opening = view;
    if (opening.phase !== "opening") return;
    const limit = setTimeout(() => show(opening), VIEW_WAIT_LIMIT_MS);
    return () => clearTimeout(limit);
  });

  // Pictures are read once their rows exist, so a complete view still waits for the ones it draws.
  $effect(() => {
    const opening = view;
    if (!openingComplete) return;
    let frame = 0;
    const showWithPictures = (): void => {
      if (dialog?.querySelector("[data-picture-missing]")) frame = requestAnimationFrame(showWithPictures);
      else show(opening);
    };
    untrack(showWithPictures);
    return () => cancelAnimationFrame(frame);
  });

  /** Who a new private channel may admit, for the people picker. */
  const pickablePeople = $derived.by((): PickablePeopleRead => {
    const read = projectMembersRead;
    if (read?.phase === "failed") return { phase: "failed", retry: () => void projectPeople.reload(projectId) };
    if (projectMembers === null) return { phase: "loading" };
    return { phase: "loaded", people: privateCandidates(projectMembers, unknownPersonName, localization.locale, blockedKeys) };
  });
  const pickedKeys = $derived(new Set(privateMembers.map((person) => person.personKey)));

  /** Why Add people cannot open the picker, null when it can: only a new private channel picks its people. */
  const addPeopleBlock = $derived(privateChannel ? null : t("chat.organization.everyoneInChannel"));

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
   * so it closes now and comes back the way it was opened once Settings is gone.
   */
  function setUpProvider(): void {
    const channelId = openedChannel?.id;
    if (!dismiss()) return;
    settingsLauncher.open("agents", {
      onClosed: () => {
        if (!channelId) paneEvents.dispatchEvent(new Event("ganbaru:chat-new-channel"));
        else if (membersOnly) {
          paneEvents.dispatchEvent(new CustomEvent(CHAT_OPEN_MEMBERS_EVENT, {
            detail: { channelId, addMembers: true } satisfies ChatOpenMembersDetail,
          }));
        } else paneEvents.dispatchEvent(new CustomEvent("ganbaru:chat-edit-channel", { detail: { channelId } }));
      },
    });
  }

  function dropAgent(agentId: string): void {
    const next = new Set(selectedAgentIds);
    next.delete(agentId);
    selectedAgentIds = next;
  }

  /** Adds the picked agents to the channel this dialog created. */
  async function addPickedAgents(channelId: string): Promise<void> {
    if (selectedAgentIds.size === 0) return;
    for (const agentId of selectedAgentIds) await chatApi.addChatChannelAgent({ channelId, agentId });
    await chat.channelAgentsChanged(channelId);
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
      if (!currentChannel) await addPickedAgents(saved.id);
      saved = chat.activeChannels.find((entry) => entry.id === saved.id) ?? saved;
      onSaved(saved, sectionId || null, currentChannel ? null : createdSetup);
    } catch (cause: unknown) {
      error = cause instanceof CollaborationError
        ? t(`collaboration.share.error.${cause.code}`)
        : chatErrorMessage(cause, t("chatErrors.actions.channelAction"));
    } finally {
      saving = false;
    }
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (activeConfirmation() !== null) return;
    if (!agentSettingsShown && members?.handleKeydown(event)) return;
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (event.key !== "Escape" || dialog?.querySelector("[data-app-floating-surface]")) return;
    event.preventDefault();
    goBack();
  }

  function openAgentSettings(): void {
    if (view.phase === "shown") view = { phase: "opening", from: view.view, to: "agentSettings" };
  }

  function showDetails(): void {
    view = { phase: "shown", view: "details" };
  }

  /** Leaves the agent settings for the rest of the dialog, else closes it. */
  function goBack(): void {
    if (agentSettingsMounted) showDetails();
    else dismiss();
  }

  onMount(() => {
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    const deactivateBack = mobileBackStack.activate({ handle: goBack });
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, nameInput?.disabled ? null : nameInput);
    });
    return () => {
      deactivateKeyboard();
      deactivateBack();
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
      {#if roleLabel}<MemberRoleChip label={roleLabel} />{/if}
      {#if entry.kind === "picked"}
        <button type="button" class="dialog-icon-button" aria-label={t("chat.organization.removePerson", entry.name)} disabled={saving || createdChannel !== null} onclick={() => dropPerson(entry.personKey)}><X size={14} /></button>
      {/if}
    {/snippet}
  </MemberRow>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class={cn("fixed inset-0 z-90 flex items-center justify-center p-4", shownView === null && "pointer-events-none opacity-0")} onclick={dismiss}>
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
    data-chat-members-panel={membersOnly ? "" : undefined}
    onclick={(event) => event.stopPropagation()}
  >
  <form class="contents" onsubmit={(event) => { event.preventDefault(); if (!membersOnly && !agentSettingsShown) void save(); }}>
    <header class={cn("flex items-center justify-between gap-3 px-5 pt-4", !membersOnly && "pb-1")}>
      <div class="flex min-w-0 items-center gap-1">
        {#if agentSettingsShown}<button type="button" class="dialog-icon-button -ml-1.5" aria-label={t("common.back")} onclick={showDetails}><ArrowLeft size={16} /></button>{/if}
        <h2 id="channel-dialog-title" class="truncate text-[1rem] font-semibold">{agentSettingsShown ? t("chat.agentAccess.title") : currentChannel ? `#${currentChannel.name}` : t("chat.channels.createTitle")}</h2>
      </div>
      <button type="button" class="dialog-icon-button" aria-label={t("common.close")} disabled={saving} onclick={dismiss}><X size={16} /></button>
    </header>

    <div class={cn("dialog-body flex min-h-0 flex-col gap-4 overflow-y-auto px-5 text-panel", membersOnly || agentSettingsShown ? "pt-1 pb-5" : "py-3")}>
      {#if currentChannel && agentSettingsMounted}
        <div class={agentSettingsShown ? "contents" : "hidden"}><ChatChannelAgentSettings bind:this={agentSettings} channel={currentChannel} /></div>
      {/if}
      <div class={agentSettingsShown ? "hidden" : "contents"}>
        {#if !membersOnly}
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
        {/if}
        {#if currentChannel}
          {#if !membersOnly}<ChatChannelPrivacy channel={currentChannel} />{/if}
          <ChatChannelMembers bind:this={members} channel={currentChannel} onOpenAgentSettings={openAgentSettings} onNewAgent={setUpProvider} onClose={onCancel} />
        {:else}
          {#if projectId}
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
                <button bind:this={addPeopleButton} type="button" class="row-text-action" aria-haspopup="dialog" aria-expanded={picker === "people"} disabled={saving || createdChannel !== null} data-add-people onclick={() => { picker = "people"; }}><UserRoundPlus size={13} />{t("chat.organization.addPeople")}</button>
              {:else}
                <UnavailableAction class="row-text-action" reason={addPeopleBlock} data-add-people><UserRoundPlus size={13} />{t("chat.organization.addPeople")}</UnavailableAction>
              {/if}
            {/snippet}
            {#snippet row(entry)}
              {@render personRow(entry)}
            {/snippet}
          </ChatMemberSection>

          {#if !startsElsewhere}
            <ChatMemberSection
              heading={t("chat.organization.agents")}
              rows={memberAgents}
              key={(agent) => agent.participant.id}
              rowName={(agent) => agent.participant.displayName}
              others={(count) => t("chat.organization.otherAgents", count)}
              empty={t("chat.organization.noAgentsInChannel")}
              avatarSize={MEMBER_AVATAR_SIZE}
            >
              {#snippet action()}
                <button bind:this={addAgentsButton} type="button" class="row-text-action" aria-haspopup="dialog" aria-expanded={picker === "agents"} data-add-agents onclick={() => { picker = "agents"; }}><Bot size={13} />{t("chat.organization.addAgents")}</button>
              {/snippet}
              {#snippet row(agent)}
                <MemberRow name={agent.participant.displayName} detail={agentSetupNote(t, agent)}>
                  {#snippet marks()}<ChatAgentMarks {agent} />{/snippet}
                  {#snippet avatar()}<ChatParticipantAvatar participant={agent.participant} {agent} size={MEMBER_AVATAR_SIZE} />{/snippet}
                  {#snippet trailing()}
                    <button type="button" class="dialog-icon-button" aria-label={t("chat.organization.removeAgent", agent.participant.displayName)} disabled={saving} onclick={() => dropAgent(agent.participant.id)}><X size={14} /></button>
                  {/snippet}
                </MemberRow>
              {/snippet}
            </ChatMemberSection>
          {/if}
        {/if}

        {#if error}<Notice class="text-panel-detail" message={error} />{/if}
      </div>
    </div>

    {#if !membersOnly && !agentSettingsShown}
      <footer class="flex justify-end gap-2 px-5 pt-2 pb-4">
        <button type="button" class="chat-secondary-button" disabled={saving} onclick={dismiss}>{t("common.cancel")}</button>
        <button type="submit" class="chat-primary-button" disabled={saving}>{#if saving}<LoaderCircle size={14} class="animate-spin" />{/if}{currentChannel ? t("common.save") : t("chat.channels.create")}</button>
      </footer>
    {/if}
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

<style>
  .channel-dialog { max-height: min(40rem, 100%); }
  .field-label { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; line-height: 1.4; }
  .dialog-icon-button { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: 0.375rem; color: var(--muted-foreground); }
  .dialog-icon-button:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .dialog-icon-button:disabled { opacity: 0.45; }
  @media (pointer: coarse) { .dialog-icon-button { width: 2.5rem; height: 2.5rem; } }
</style>
