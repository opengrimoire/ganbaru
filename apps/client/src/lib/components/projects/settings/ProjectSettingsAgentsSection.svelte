<script lang="ts">
  import { untrack } from "svelte";
  import Bot from "@lucide/svelte/icons/bot";
  import X from "@lucide/svelte/icons/x";
  import { loadAgentAccess, publishAgent } from "$lib/api/agent-grants";
  import { listChatAgents } from "$lib/api/chat/coordination";
  import { readChatSettings } from "$lib/api/chat/settings";
  import { onCollaborationChanged } from "$lib/api/collaboration";
  import {
    addProjectAgent,
    previewProjectAgentRemoval,
    removeProjectAgent,
    type ProjectRosterAgent,
  } from "$lib/api/project-agents";
  import type { ChatAiAgentRead, ChatParticipantRead } from "$lib/chat/contracts";
  import ChatAgentMarks from "$lib/components/chat/identity/ChatAgentMarks.svelte";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import type { ParticipantSelection } from "$lib/components/contacts/model";
  import ParticipantPicker from "$lib/components/contacts/ParticipantPicker.svelte";
  import { loadChatParticipantAvatar, type ChatParticipantAvatarComponent } from "$lib/components/people/agent-avatar-loader";
  import AgentGrantsPanel from "$lib/components/sharing/AgentGrantsPanel.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getChat } from "$lib/stores/chat.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { getProjectRoster } from "$lib/stores/project-roster.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import ProjectSettingsSectionHeading from "./ProjectSettingsSectionHeading.svelte";

  /**
   * The agents added to the project. Only these agents are offered to its tasks, person fields, the People cells of its
   * pages, and its Chat channels. A person adds their own agents, publishing them first in a shared project, and each
   * of their agents there carries who else may ask it for work. Removing one confirms how many of the project's channels
   * it leaves. Rows and Add agents read like a channel's member list.
   */
  let {
    projectId,
    canEdit,
    onClose,
  }: {
    projectId: string;
    /** Whether this person may change the project's tasks, which adding an agent needs. */
    canEdit: boolean;
    /** Closes the project settings before Settings opens to set up a new agent. */
    onClose: () => void;
  } = $props();

  const AVATAR_SIZE = 26;

  /** An agent of this person that can be added: not archived and not removed from Settings. */
  interface OwnAgent {
    agentId: string;
    name: string;
    providerLabel: string;
    /** The agent as the picker lists it. */
    read: ChatAiAgentRead;
  }

  /**
   * The agents a person may add, read apart from the roster so the roster shows from the shared project roster at once
   * while Add agents waits only for this.
   */
  type OfferRead =
    | { phase: "loading"; projectId: string }
    | { phase: "loaded"; projectId: string; own: OwnAgent[]; shared: boolean }
    | { phase: "failed"; projectId: string };

  /** One change and the agent it is for, kept on failure so the error shows beside the section. */
  type Change =
    | { phase: "idle" }
    | { phase: "running"; agentId: string }
    | { phase: "failed"; message: string };

  /** The removal waiting for confirmation, with how many of the project's channels the agent leaves. */
  type Removal = { phase: "idle" } | { phase: "confirming"; agent: ProjectRosterAgent; name: string; channels: number };

  const localization = getLocalization();
  const { t } = localization;
  const people = getProjectPeople();
  const projectRoster = getProjectRoster();
  const chat = getChat();
  let offer = $state.raw<OfferRead>({ phase: "loading", projectId: "" });
  let change = $state.raw<Change>({ phase: "idle" });
  let removal = $state.raw<Removal>({ phase: "idle" });
  let request = 0;
  let agentAvatar = $state.raw<ChatParticipantAvatarComponent | null>(null);
  let pickerOpen = $state(false);
  let addButton = $state<HTMLButtonElement | null>(null);
  const launcher = getSettingsLauncher();

  const rosterRead = $derived(projectRoster.read(projectId));
  /** The roster to show: the latest read, or the last one while a reread runs, so reopening shows it at once. */
  const roster = $derived(rosterRead.phase === "loaded" ? rosterRead.roster : rosterRead.phase === "loading" ? rosterRead.previous : null);
  const shownOffer = $derived<OfferRead>(offer.projectId === projectId ? offer : { phase: "loading", projectId });
  const shared = $derived(shownOffer.phase === "loaded" && shownOffer.shared);
  const labels = $derived(people.labels(projectId));
  /** This person's agents already on the roster, which the picker shows as added. */
  const rosterAgentIds = $derived(new Set((roster ?? []).flatMap((agent) => (agent.localAgentId === null ? [] : [agent.localAgentId]))));
  const ownAgents = $derived(shownOffer.phase === "loaded" ? shownOffer.own.map((agent) => agent.read) : []);

  $effect(() => {
    loadChatParticipantAvatar().then(
      (component) => {
        agentAvatar = component;
      },
      (error: unknown) => {
        console.error("load Chat participant avatar failed", error);
      },
    );
  });

  $effect(() => {
    const target = projectId;
    untrack(() => {
      // The settings dialog starts the roster read as it opens, so a read already running is not started again.
      if (projectRoster.read(target).phase !== "loading") projectRoster.refresh(target);
      void loadOffer(target);
    });
    const stop = onCollaborationChanged(() => {
      projectRoster.refresh(target);
      void loadOffer(target);
    });
    return () => {
      void stop.then((unlisten) => unlisten(), (error: unknown) => console.error("Listen for collaboration changes failed", error));
    };
  });
  $effect(() => {
    people.ensure(projectId);
  });

  /** Provider family names by id, best effort: an agent of an unnamed family shows its family id. */
  async function readFamilyNames(): Promise<Map<string, string>> {
    try {
      const settings = await readChatSettings();
      return new Map(settings.providerFamilies.map((family) => [family.familyId, family.displayName]));
    } catch (cause: unknown) {
      console.error("Read provider family names failed", cause);
      return new Map();
    }
  }

  async function readOwnAgents(): Promise<OwnAgent[]> {
    const [agents, families] = await Promise.all([listChatAgents(false), readFamilyNames()]);
    return agents
      .filter((agent) => agent.participant.archivedAt === null && agent.hiddenAt === null)
      .map((agent) => ({
        agentId: agent.participant.id,
        name: agent.participant.displayName,
        providerLabel: families.get(agent.providerFamilyId) ?? agent.providerFamilyId,
        read: agent,
      }));
  }

  /** Reads the agents this person may add to `target` and whether it is shared, ignoring a reply a newer read replaced. */
  async function loadOffer(target: string): Promise<void> {
    const current = ++request;
    if (offer.projectId !== target || offer.phase === "failed") offer = { phase: "loading", projectId: target };
    try {
      const [own, access] = await Promise.all([
        readOwnAgents(),
        loadAgentAccess({ kind: "scope", scope: { kind: "project", rootKey: target } }),
      ]);
      if (current !== request) return;
      offer = { phase: "loaded", projectId: target, own, shared: access.home !== "personal" };
    } catch (error: unknown) {
      console.error("Read the agents a project offers failed", error);
      if (current !== request) return;
      offer = { phase: "failed", projectId: target };
    }
  }

  function landRoster(target: string, roster: ProjectRosterAgent[]): void {
    projectRoster.land(target, roster);
    people.refreshAgents(target);
  }

  /** Adds one of this person's agents, publishing it first in a shared project; false when it failed. */
  async function add(agentId: string): Promise<boolean> {
    if (shownOffer.phase !== "loaded") return false;
    const target = projectId;
    const agent = shownOffer.own.find((entry) => entry.agentId === agentId);
    if (agent === undefined) return false;
    change = { phase: "running", agentId };
    try {
      if (shownOffer.shared) {
        const access = await loadAgentAccess({ kind: "scope", scope: { kind: "project", rootKey: target } });
        const published = access.published.some((entry) => entry.agentId === agentId);
        if (!published && access.spaceId !== null) {
          await publishAgent({ spaceId: access.spaceId, agentId, name: agent.name, hue: keyHue(agentId), providerLabel: agent.providerLabel });
        }
      }
      landRoster(target, await addProjectAgent(target, agentId));
      change = { phase: "idle" };
      return true;
    } catch (error: unknown) {
      console.error("Add a project agent failed", error);
      change = { phase: "failed", message: userErrorMessage(error, t("projects.settings.agents.addFailed")) };
      return false;
    }
  }

  /** Adds the agents chosen in the picker one at a time, stopping at the first failure or a change of project. */
  async function addAgents(selection: ParticipantSelection): Promise<void> {
    pickerOpen = false;
    const target = projectId;
    for (const agent of selection.agents) {
      if (projectId !== target || !(await add(agent.participant.id))) return;
    }
  }

  /** Leaves the project settings for Settings, where a new agent is set up. */
  function newAgent(): void {
    pickerOpen = false;
    onClose();
    launcher.open("agents");
  }

  async function askRemove(agent: ProjectRosterAgent): Promise<void> {
    change = { phase: "running", agentId: agent.participantId };
    try {
      const channels = await previewProjectAgentRemoval(projectId, agent.participantId);
      change = { phase: "idle" };
      removal = { phase: "confirming", agent, name: agentName(agent), channels };
    } catch (error: unknown) {
      console.error("Preview a project agent removal failed", error);
      change = { phase: "failed", message: userErrorMessage(error, t("projects.settings.agents.removeFailed")) };
    }
  }

  async function confirmRemove(): Promise<void> {
    if (removal.phase !== "confirming") return;
    const { agent } = removal;
    const target = projectId;
    removal = { phase: "idle" };
    change = { phase: "running", agentId: agent.participantId };
    try {
      landRoster(target, await removeProjectAgent(target, agent.participantId));
      change = { phase: "idle" };
    } catch (error: unknown) {
      console.error("Remove a project agent failed", error);
      change = { phase: "failed", message: userErrorMessage(error, t("projects.settings.agents.removeFailed")) };
    }
  }

  function agentName(agent: ProjectRosterAgent): string {
    return agent.name ?? t("projects.settings.agents.unknownAgent");
  }

  /** The owner's name for another person's agent; this person's own agents show no owner. */
  function ownerName(agent: ProjectRosterAgent): string | null {
    if (agent.localAgentId !== null || agent.ownerPersonId === null) return null;
    const label = labels(agent.ownerPersonId);
    if (label?.isSelf) return null;
    return label?.name ?? t("collaboration.share.unknownPerson");
  }

  /** This person's own agent behind a roster row, which its marks describe; null for another person's agent. */
  function ownIdentity(agent: ProjectRosterAgent): ChatAiAgentRead | null {
    if (agent.localAgentId === null) return null;
    return chat.agentIdentities.find((identity) => identity.participant.id === agent.localAgentId) ?? null;
  }

  function participant(agent: ProjectRosterAgent): ChatParticipantRead {
    return {
      id: agent.localAgentId ?? agent.participantId,
      kind: "ai_agent",
      displayName: agentName(agent),
      avatar: { schemaVersion: 1, value: {} },
      revision: 0,
      archivedAt: null,
    };
  }
</script>

<section class="flex flex-col gap-2">
  <div class="flex min-w-0 items-center gap-1">
    <div class="min-w-0 flex-1">
      <ProjectSettingsSectionHeading label={t("projects.settings.agents.heading")} />
    </div>
    {#if canEdit}
      <!-- Add agents shows with the section and waits, disabled, only for the agents it offers. -->
      <button
        bind:this={addButton}
        type="button"
        class="row-text-action"
        aria-haspopup="dialog"
        aria-expanded={pickerOpen}
        aria-busy={change.phase === "running" || shownOffer.phase === "loading"}
        disabled={change.phase === "running" || shownOffer.phase !== "loaded"}
        data-project-agents-add
        onclick={() => { pickerOpen = !pickerOpen; }}
      ><Bot size={13} /><span>{t("projects.settings.agents.add")}</span></button>
    {/if}
  </div>
  {#if change.phase === "failed"}
    <Notice message={change.message} onDismiss={() => { change = { phase: "idle" }; }} />
  {/if}
  {#if shownOffer.phase === "failed"}
    <Notice message={t("projects.settings.agents.readFailed")} onRetry={() => loadOffer(projectId)} />
  {/if}
  {#if roster === null}
    {#if rosterRead.phase === "failed"}
      <Notice message={t("projects.settings.agents.readFailed")} onRetry={() => projectRoster.refresh(projectId)} />
    {:else}
      <Loading layout="rows" rows={1} label={t("projects.settings.agents.loading")} />
    {/if}
  {:else}
    {#if roster.length === 0}
      <p class="px-1 text-panel-detail text-muted-foreground">{t("projects.settings.agents.empty")}</p>
    {:else}
      <ul class="grid">
        {#each roster as agent (agent.participantId)}
          {@const owner = ownerName(agent)}
          {@const name = agentName(agent)}
          {@const own = ownIdentity(agent)}
          <MemberRow {name} detail={agent.available ? owner : t("projects.settings.agents.unavailable")}>
            {#snippet marks()}{#if own}<ChatAgentMarks agent={own} />{/if}{/snippet}
            {#snippet avatar()}
              {#if agentAvatar}
                {@const AgentAvatar = agentAvatar}
                <AgentAvatar participant={participant(agent)} size={AVATAR_SIZE} />
              {:else}
                <span class="agent-avatar-fallback" style:width={`${AVATAR_SIZE}px`} style:height={`${AVATAR_SIZE}px`} aria-hidden="true">{name.slice(0, 1).toLocaleUpperCase()}</span>
              {/if}
            {/snippet}
            {#snippet trailing()}
              {#if change.phase === "running" && change.agentId === agent.participantId}
                <Loading layout="inline" delay={0} label={t("projects.settings.agents.loading")} />
              {/if}
              {#if agent.removable}
                <button
                  type="button"
                  class="agent-icon"
                  aria-label={t("projects.settings.agents.remove", name)}
                  data-app-tooltip={t("projects.settings.agents.remove", name)}
                  disabled={change.phase === "running"}
                  onclick={() => void askRemove(agent)}
                ><X size={14} /></button>
              {/if}
            {/snippet}
            {#snippet below()}
              {#if shared && agent.localAgentId !== null && agent.available}
                <div class="agent-below">
                  <AgentGrantsPanel
                    place={{ kind: "scope", scope: { kind: "project", rootKey: projectId } }}
                    agentId={agent.localAgentId}
                  />
                </div>
              {/if}
            {/snippet}
          </MemberRow>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

{#if pickerOpen && addButton !== null && shownOffer.phase === "loaded"}
  <ParticipantPicker
    anchor={addButton}
    title={t("projects.settings.agents.add")}
    agents={ownAgents}
    memberAgentIds={rosterAgentIds}
    includeContacts={false}
    includeAgents
    onConfirm={addAgents}
    onClose={() => { pickerOpen = false; }}
    onNewAgent={newAgent}
  />
{/if}

{#if removal.phase === "confirming"}
  <ConfirmDialog
    title={t("projects.settings.agents.removeTitle", removal.name)}
    message={t("projects.settings.agents.removeMessage", removal.channels)}
    confirmLabel={t("projects.settings.agents.removeConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void confirmRemove()}
    onCancel={() => (removal = { phase: "idle" })}
  />
{/if}

<style>
  .agent-avatar-fallback { display: grid; flex: 0 0 auto; place-items: center; border-radius: 22%; background: var(--muted); color: var(--muted-foreground); }
  .agent-icon { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--radius-floating-item); color: var(--muted-foreground); }
  .agent-icon:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .agent-icon:disabled { opacity: 0.4; }
  .agent-below { padding: 0 0.375rem 0.375rem calc(0.375rem + 26px + 0.6rem); }
  @media (pointer: coarse) { .agent-icon { width: 2.5rem; height: 2.5rem; } }
</style>
