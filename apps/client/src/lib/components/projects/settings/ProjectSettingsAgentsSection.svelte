<script lang="ts">
  import { untrack } from "svelte";
  import X from "@lucide/svelte/icons/x";
  import { loadAgentAccess, publishAgent } from "$lib/api/agent-grants";
  import { listChatAgents } from "$lib/api/chat/coordination";
  import { readChatSettings } from "$lib/api/chat/settings";
  import { onCollaborationChanged } from "$lib/api/collaboration";
  import {
    addProjectAgent,
    loadProjectAgents,
    previewProjectAgentRemoval,
    removeProjectAgent,
    type ProjectRosterAgent,
  } from "$lib/api/project-agents";
  import type { ChatParticipantRead } from "$lib/chat/contracts";
  import { loadChatParticipantAvatar, type ChatParticipantAvatarComponent } from "$lib/components/people/agent-avatar-loader";
  import AgentGrantsPanel from "$lib/components/sharing/AgentGrantsPanel.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { getProjectRoster } from "$lib/stores/project-roster.svelte";
  import ProjectSettingsSectionHeading from "./ProjectSettingsSectionHeading.svelte";

  /**
   * The agents added to the project. Only these agents are offered to its tasks, person fields, the People cells of its
   * pages, and its Chat channels. A person adds their own agents, publishing them first in a shared project, and each
   * of their agents there carries who else may ask it for work. Removing one confirms how many of the project's channels
   * it leaves.
   */
  let {
    projectId,
    canEdit,
  }: {
    projectId: string;
    /** Whether this person may change the project's tasks, which adding an agent needs. */
    canEdit: boolean;
  } = $props();

  const AVATAR_SIZE = 22;

  /** An agent of this person that can be added: not archived and not removed from Settings. */
  interface OwnAgent {
    agentId: string;
    name: string;
    providerLabel: string;
  }

  /** The roster and this person's agents, read together for one project. */
  type RosterRead =
    | { phase: "loading"; projectId: string }
    | { phase: "loaded"; projectId: string; roster: ProjectRosterAgent[]; own: OwnAgent[]; shared: boolean }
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
  let read = $state.raw<RosterRead>({ phase: "loading", projectId: "" });
  let change = $state.raw<Change>({ phase: "idle" });
  let removal = $state.raw<Removal>({ phase: "idle" });
  let request = 0;
  let agentAvatar = $state.raw<ChatParticipantAvatarComponent | null>(null);

  const shownRead = $derived<RosterRead>(read.projectId === projectId ? read : { phase: "loading", projectId });
  const labels = $derived(people.labels(projectId));
  const addOptions = $derived.by(() => {
    if (shownRead.phase !== "loaded") return [];
    const onRoster = new Set(shownRead.roster.map((agent) => agent.localAgentId ?? agent.participantId));
    return shownRead.own.filter((agent) => !onRoster.has(agent.agentId)).map((agent) => ({ value: agent.agentId, label: agent.name }));
  });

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
    untrack(() => void load(target));
    const stop = onCollaborationChanged(() => void load(target));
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
      }));
  }

  async function load(target: string): Promise<void> {
    const current = ++request;
    if (read.projectId !== target || read.phase === "failed") read = { phase: "loading", projectId: target };
    try {
      const [roster, own, access] = await Promise.all([
        loadProjectAgents(target),
        readOwnAgents(),
        loadAgentAccess({ kind: "scope", scope: { kind: "project", rootKey: target } }),
      ]);
      if (current !== request) return;
      read = { phase: "loaded", projectId: target, roster, own, shared: access.home !== "personal" };
    } catch (error: unknown) {
      console.error("Read the project agents failed", error);
      if (current !== request) return;
      read = { phase: "failed", projectId: target };
    }
  }

  function landRoster(target: string, roster: ProjectRosterAgent[]): void {
    if (read.phase === "loaded" && read.projectId === target) read = { ...read, roster };
    projectRoster.land(target, roster);
    people.refreshAgents(target);
  }

  async function add(agentId: string): Promise<void> {
    if (shownRead.phase !== "loaded") return;
    const target = projectId;
    const agent = shownRead.own.find((entry) => entry.agentId === agentId);
    if (agent === undefined) return;
    change = { phase: "running", agentId };
    try {
      if (shownRead.shared) {
        const access = await loadAgentAccess({ kind: "scope", scope: { kind: "project", rootKey: target } });
        const published = access.published.some((entry) => entry.agentId === agentId);
        if (!published && access.spaceId !== null) {
          await publishAgent({ spaceId: access.spaceId, agentId, name: agent.name, hue: keyHue(agentId), providerLabel: agent.providerLabel });
        }
      }
      landRoster(target, await addProjectAgent(target, agentId));
      change = { phase: "idle" };
    } catch (error: unknown) {
      console.error("Add a project agent failed", error);
      change = { phase: "failed", message: userErrorMessage(error, t("projects.settings.agents.addFailed")) };
    }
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
      <ProjectSettingsSectionHeading label={t("projects.settings.agents.heading")} count={shownRead.phase === "loaded" ? shownRead.roster.length : null} />
    </div>
    {#if canEdit && shownRead.phase === "loaded"}
      <Select
        value=""
        options={addOptions}
        onChange={(agentId) => void add(agentId)}
        triggerLabel={t("projects.settings.agents.add")}
        ariaLabel={t("projects.settings.agents.add")}
        emptyLabel={t("projects.settings.agents.noneToAdd")}
        showActiveCheck={false}
        appearance="quiet"
        disabled={change.phase === "running"}
      />
    {/if}
  </div>
  {#if shownRead.phase === "loading"}
    <Loading layout="rows" rows={1} label={t("projects.settings.agents.loading")} />
  {:else if shownRead.phase === "failed"}
    <Notice message={t("projects.settings.agents.readFailed")} onRetry={() => load(projectId)} />
  {:else}
    {#if change.phase === "failed"}
      <Notice message={change.message} />
    {/if}
    {#if shownRead.roster.length > 0}
      <ul class="flex flex-col gap-1">
        {#each shownRead.roster as agent (agent.participantId)}
          {@const owner = ownerName(agent)}
          <li class="flex min-w-0 flex-col">
            <div class="flex min-h-(--control-height) min-w-0 items-center gap-2 px-1.5">
              {#if agentAvatar}
                {@const AgentAvatar = agentAvatar}
                <AgentAvatar participant={participant(agent)} size={AVATAR_SIZE} />
              {:else}
                <span class="grid size-5.5 shrink-0 place-items-center rounded-[22%] bg-muted text-muted-foreground" aria-hidden="true">
                  {agentName(agent).slice(0, 1).toLocaleUpperCase()}
                </span>
              {/if}
              <span class="min-w-0 flex-1 truncate text-[0.8rem]" class:text-muted-foreground={!agent.available} dir="auto">{agentName(agent)}</span>
              {#if !agent.available}
                <span class="shrink-0 text-panel-detail text-muted-foreground">{t("projects.settings.agents.unavailable")}</span>
              {:else if owner !== null}
                <span class="max-w-1/2 shrink-0 truncate text-panel-detail text-muted-foreground" title={owner}>{owner}</span>
              {/if}
              {#if agent.removable}
                <button
                  type="button"
                  class="grid size-(--control-height) shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50"
                  aria-label={t("projects.settings.agents.remove", agentName(agent))}
                  title={t("projects.settings.agents.remove", agentName(agent))}
                  disabled={change.phase === "running"}
                  onclick={() => void askRemove(agent)}
                >
                  <X size={14} />
                </button>
              {/if}
            </div>
            {#if shownRead.shared && agent.localAgentId !== null && agent.available}
              <div class="pl-8">
                <AgentGrantsPanel
                  place={{ kind: "scope", scope: { kind: "project", rootKey: projectId } }}
                  headingClass="menu-label"
                  agentId={agent.localAgentId}
                />
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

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
