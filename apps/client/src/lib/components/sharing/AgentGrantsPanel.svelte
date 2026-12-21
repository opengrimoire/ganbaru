<script lang="ts">
  import { onDestroy } from "svelte";
  import Users from "@lucide/svelte/icons/users";
  import X from "@lucide/svelte/icons/x";
  import {
    AGENT_GRANT_CEILINGS,
    loadAgentAccess,
    publishAgent,
    revokeAgentGrant,
    setAgentGrant,
    type AgentAccess,
    type AgentAccessPlace,
    type AgentGrantCeiling,
  } from "$lib/api/agent-grants";
  import { normalizeCollaborationError, onCollaborationChanged } from "$lib/api/collaboration";
  import { listChatAgents } from "$lib/api/chat/coordination";
  import { readChatSettings } from "$lib/api/chat/settings";
  import {
    buildAgentGrantsView,
    type AgentGrantCandidate,
    type AgentGrantEntry,
    type AgentGrantsAgent,
    type LocalAgentChoice,
  } from "$lib/chat/agents/agent-grants-model";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import SharePersonAvatar from "./SharePersonAvatar.svelte";
  import { keyHue } from "./person-color";

  /**
   * Who may ask this person's agents for work in the shared space a Chat channel or shared item belongs to, and how far
   * each grant reaches. A grant names one person or everyone with access, at Talk, Read, or Ask and never Own; the first
   * grant to an agent publishes it into the space. Every read and change shows its error with a retry in place. A
   * channel or item in the personal space draws nothing, since nobody else could be granted there.
   */
  let {
    place,
    headingClass,
    quietWhileLoading = false,
    onBeforeOpenSettings,
    agentId = null,
  }: {
    place: AgentAccessPlace;
    headingClass: string;
    /**
     * Shows only this local agent's grants, without the heading and the space description, for a host that lists the
     * agent itself, such as a project's Agents section.
     */
    agentId?: string | null;
    /** Draws nothing until the first read settles, for a host where most places turn out personal. */
    quietWhileLoading?: boolean;
    /** Lets a floating host close itself before Settings opens over it. */
    onBeforeOpenSettings?: () => void;
  } = $props();

  const uid = $props.id();
  const headingId = `agent-grants-${uid}`;

  type LoadState =
    | { phase: "loading" }
    | { phase: "loaded"; access: AgentAccess; local: LocalAgentChoice[]; rereadFailed: boolean }
    | { phase: "failed"; message: string };

  /** One change and where it was asked from, kept on failure so its retry runs the same change again. */
  type Mutation =
    | { phase: "idle" }
    | { phase: "running"; at: string }
    | { phase: "failed"; at: string; message: string; run: () => Promise<void> };

  const { t } = getLocalization();
  const launcher = getSettingsLauncher();
  let load = $state.raw<LoadState>({ phase: "loading" });
  let mutation = $state.raw<Mutation>({ phase: "idle" });
  let request = 0;
  /** This device's agents, read once per mount and again after Settings closes; a collaboration change does not alter them. */
  let localAgents: LocalAgentChoice[] | null = null;
  /** Whether a read of the shown place has settled once, so a retry shows its progress even where the first read stays quiet. */
  let settled = $state(false);

  const view = $derived.by(() => {
    if (load.phase !== "loaded") return null;
    const built = buildAgentGrantsView(load.access, load.local);
    if (agentId === null || built.kind !== "agents") return built;
    return { ...built, agents: built.agents.filter((agent) => agent.agentId === agentId) };
  });
  const ceilingOptions = $derived(AGENT_GRANT_CEILINGS.map((ceiling) => ({ value: ceiling, label: t(`chat.agentAccess.levels.${ceiling}`) })));

  function samePlace(left: AgentAccessPlace, right: AgentAccessPlace): boolean {
    if (left.kind === "channel") return right.kind === "channel" && left.channelId === right.channelId;
    return right.kind === "scope" && left.scope.kind === right.scope.kind && left.scope.rootKey === right.scope.rootKey;
  }

  /**
   * Provider family names by id and the families whose account works only for this person, best effort: an agent of an
   * unnamed family shows its family id, and without settings the panel claims nothing about an account.
   */
  async function readFamilies(): Promise<{ names: ReadonlyMap<string, string>; ownerOnly: ReadonlySet<string> }> {
    try {
      const settings = await readChatSettings();
      return {
        names: new Map(settings.providerFamilies.map((family) => [family.familyId, family.displayName])),
        ownerOnly: new Set(settings.ownerOnlyFamilies),
      };
    } catch (cause: unknown) {
      console.error("Read provider families failed", cause);
      return { names: new Map(), ownerOnly: new Set() };
    }
  }

  /** This device's agents that can be published: not archived and not removed from Settings. */
  async function readLocalAgents(): Promise<LocalAgentChoice[]> {
    if (localAgents !== null) return localAgents;
    const [agents, families] = await Promise.all([listChatAgents(false), readFamilies()]);
    localAgents = agents
      .filter((agent) => agent.participant.archivedAt === null && agent.hiddenAt === null)
      .map((agent) => ({
        agentId: agent.participant.id,
        name: agent.participant.displayName,
        providerLabel: families.names.get(agent.providerFamilyId) ?? agent.providerFamilyId,
        ownerOnly: families.ownerOnly.has(agent.providerFamilyId),
      }));
    return localAgents;
  }

  async function read(target: AgentAccessPlace): Promise<void> {
    const current = ++request;
    try {
      const [access, local] = await Promise.all([loadAgentAccess(target), readLocalAgents()]);
      if (current !== request || !samePlace(target, place)) return;
      load = { phase: "loaded", access, local, rereadFailed: false };
      settled = true;
    } catch (cause: unknown) {
      if (current !== request) return;
      console.error("Read agent access failed", cause);
      load = load.phase === "loaded"
        ? { ...load, rereadFailed: true }
        : { phase: "failed", message: t("collaboration.agentGrants.loadFailed") };
      settled = true;
    }
  }

  function retryLoad(): void {
    load = { phase: "loading" };
    void read(place);
  }

  function errorText(cause: unknown): string {
    return t(`collaboration.share.error.${normalizeCollaborationError(cause).code}`);
  }

  /** Runs one change at a time; its end rereads access, and a failure keeps the change for its retry. */
  async function change(at: string, run: () => Promise<void>): Promise<void> {
    if (mutation.phase === "running") return;
    mutation = { phase: "running", at };
    try {
      await run();
      mutation = { phase: "idle" };
    } catch (cause: unknown) {
      mutation = { phase: "failed", at, message: errorText(cause), run };
    }
    await read(place);
  }

  function retryChange(): void {
    if (mutation.phase !== "failed") return;
    const { at, run } = mutation;
    mutation = { phase: "idle" };
    void change(at, run);
  }

  /** Publishes the agent when no grant has yet, then grants at Talk. */
  function grant(spaceId: string, agent: AgentGrantsAgent, candidate: AgentGrantCandidate): void {
    void change(`${agent.agentId}:add`, async () => {
      const published = load.phase === "loaded" && load.access.published.some((entry) => entry.agentId === agent.agentId);
      if (!published) {
        await publishAgent({ spaceId, agentId: agent.agentId, name: agent.name, hue: keyHue(agent.agentId), providerLabel: agent.providerLabel });
      }
      await setAgentGrant(spaceId, agent.agentId, candidate.grantee, "talk");
    });
  }

  function setCeiling(spaceId: string, agent: AgentGrantsAgent, entry: AgentGrantEntry, ceiling: AgentGrantCeiling): void {
    if (ceiling === entry.ceiling) return;
    void change(`${agent.agentId}:${entry.key}`, () => setAgentGrant(spaceId, agent.agentId, entry.requestGrantee, ceiling));
  }

  function revoke(spaceId: string, agent: AgentGrantsAgent, entry: AgentGrantEntry): void {
    void change(`${agent.agentId}:${entry.key}`, () => revokeAgentGrant(spaceId, agent.agentId, entry.requestGrantee));
  }

  function readCeiling(value: string): AgentGrantCeiling | null {
    return AGENT_GRANT_CEILINGS.find((ceiling) => ceiling === value) ?? null;
  }

  function openAgentSettings(): void {
    onBeforeOpenSettings?.();
    launcher.open("agents");
  }

  /** Opens the providers of this device, and reads their accounts again once Settings closes. */
  function openProviderSettings(): void {
    onBeforeOpenSettings?.();
    launcher.open("agents", {
      agentsSubsection: "providers",
      onClosed: () => {
        if (disposed) return;
        localAgents = null;
        void read(place);
      },
    });
  }

  function entryName(entry: AgentGrantEntry): string {
    if (entry.everyone) return t("collaboration.agentGrants.everyone");
    return entry.name ?? t("collaboration.share.unknownPerson");
  }

  function candidateName(candidate: AgentGrantCandidate): string {
    if (candidate.everyone) return t("collaboration.agentGrants.everyone");
    return candidate.name ?? t("collaboration.share.unknownPerson");
  }

  function entryStanding(agent: AgentGrantsAgent, entry: AgentGrantEntry): string | null {
    if (entry.status === null || entry.status === "active") {
      return agent.ownerOnly ? t("collaboration.agentGrants.paused") : null;
    }
    return t(`collaboration.agentGrants.standing.${entry.status}`);
  }

  let shownPlace: AgentAccessPlace | null = null;
  $effect(() => {
    const target = place;
    if (shownPlace !== null && samePlace(shownPlace, target)) return;
    shownPlace = target;
    load = { phase: "loading" };
    settled = false;
    mutation = { phase: "idle" };
    void read(target);
  });

  // A grant, a publish, or a member change from another device reaches this panel as a collaboration change.
  let disposed = false;
  let unlisten: (() => void) | null = null;
  onCollaborationChanged(() => { if (mutation.phase !== "running") void read(place); }).then(
    (stop) => { if (disposed) stop(); else unlisten = stop; },
    (error: unknown) => console.error("Listen for agent access changes failed", error),
  );
  onDestroy(() => {
    disposed = true;
    unlisten?.();
  });
</script>

{#snippet failureAt(at: string)}
  {#if mutation.phase === "failed" && mutation.at === at}
    <Notice
      class="text-panel-detail"
      message={mutation.message}
      onRetry={retryChange}
      retryLabel={t("collaboration.share.retry")}
      onDismiss={() => { mutation = { phase: "idle" }; }}
      copy={false}
    />
  {/if}
{/snippet}

{#if !(view !== null && view.kind === "blocked" && view.block === "personal") && !(quietWhileLoading && !settled)}
<section class="grid gap-2" aria-labelledby={headingId} aria-busy={load.phase === "loading" || mutation.phase === "running"}>
  <h3 id={headingId} class={agentId === null ? headingClass : "sr-only"}>{t("collaboration.agentGrants.heading")}</h3>
  {#if load.phase === "loaded" && load.rereadFailed}
    <Notice class="text-panel-detail" message={t("collaboration.agentGrants.rereadFailed")} onRetry={() => read(place)} retryLabel={t("collaboration.share.retry")} copy={false} />
  {/if}
  {#if load.phase === "loading"}
    <Loading layout="rows" rows={2} label={t("collaboration.agentGrants.loading")} />
  {:else if load.phase === "failed"}
    <Notice class="text-panel-detail" message={load.message} onRetry={retryLoad} retryLabel={t("collaboration.share.retry")} copy={false} />
  {:else if view !== null && view.kind === "blocked" && view.block !== "personal"}
    <p class="grants-detail">{t(`collaboration.agentGrants.block.${view.block}`)}</p>
  {:else if view !== null && view.kind === "agents"}
    {@const spaceId = view.spaceId}
    {#if agentId === null}
    <p class="grants-detail">{view.spaceTitle === null ? t("collaboration.agentGrants.descriptionUnnamed") : t("collaboration.agentGrants.description", view.spaceTitle)}</p>
    {/if}
    {#if view.agents.length === 0 && agentId === null}
      <p class="grants-detail">
        <span>{t("collaboration.agentGrants.noAgents")}</span>
        <button type="button" class="grants-link" onclick={openAgentSettings}>{t("collaboration.agentGrants.openSettings")}</button>
      </p>
    {/if}
    <ul class="grid gap-3">
      {#each view.agents as agent (agent.agentId)}
        {@const addAt = `${agent.agentId}:add`}
        <li class="grid gap-1">
          {#if agentId === null}
          <div class="flex min-w-0 items-baseline gap-2">
            <span class="grants-name" dir="auto">{agent.name}</span>
            <span class="grants-detail shrink-0">{agent.providerLabel}</span>
          </div>
          {/if}
          {#if agent.ownerOnly}
            <p class="grants-detail">
              <span>{t("collaboration.agentGrants.ownerOnly")}</span>
              <button type="button" class="grants-link" onclick={openProviderSettings}>{t("collaboration.agentGrants.openProviderSettings")}</button>
            </p>
          {:else if agent.grants.length === 0}
            <p class="grants-detail">{t("collaboration.agentGrants.notOffered")}</p>
          {/if}
          {#if agent.grants.length > 0}
            <ul class="grid">
              {#each agent.grants as entry (entry.key)}
                {@const at = `${agent.agentId}:${entry.key}`}
                {@const name = entryName(entry)}
                {@const standing = entryStanding(agent, entry)}
                <li class="grid gap-1">
                  <div class="grant-row">
                    {#if entry.everyone}
                      <span class="grant-everyone" aria-hidden="true"><Users size={14} /></span>
                    {:else}
                      <SharePersonAvatar personKey={entry.requestGrantee} {name} hue={entry.hue} size={22} />
                    {/if}
                    <div class="grant-person">
                      <span class="grants-person" dir="auto">{name}</span>
                      {#if standing !== null}<span class="grants-detail">{standing}</span>{/if}
                    </div>
                    <div class="grant-controls">
                    {#if mutation.phase === "running" && mutation.at === at}<Loading layout="inline" delay={0} />{/if}
                    <Select
                      inline
                      appearance="quiet"
                      class="w-auto shrink-0"
                      value={entry.ceiling}
                      options={ceilingOptions}
                      ariaLabel={t("collaboration.agentGrants.ceilingLabel", name, agent.name)}
                      disabled={!entry.editable || agent.ownerOnly || mutation.phase === "running"}
                      onChange={(value) => { const ceiling = readCeiling(value); if (ceiling !== null) setCeiling(spaceId, agent, entry, ceiling); }}
                    />
                    <button
                      type="button"
                      class="grant-revoke"
                      aria-label={t("collaboration.agentGrants.revoke", name, agent.name)}
                      title={t("collaboration.agentGrants.revoke", name, agent.name)}
                      disabled={mutation.phase === "running"}
                      onclick={() => revoke(spaceId, agent, entry)}
                    ><X size={14} /></button>
                    </div>
                  </div>
                  <p class="grants-detail">{t(`chat.agentAccess.descriptions.${entry.ceiling}`)}</p>
                  {@render failureAt(at)}
                </li>
              {/each}
            </ul>
          {/if}
          {#if agent.candidates.length > 0}
            <div class="flex min-w-0 items-center gap-2">
              <Select
                inline
                class="min-w-0 flex-1"
                value=""
                triggerLabel={t("collaboration.agentGrants.allow")}
                options={agent.candidates.map((candidate) => ({ value: candidate.grantee, label: candidateName(candidate) }))}
                ariaLabel={t("collaboration.agentGrants.allowLabel", agent.name)}
                showActiveCheck={false}
                disabled={mutation.phase === "running"}
                onChange={(value) => { const candidate = agent.candidates.find((entry) => entry.grantee === value); if (candidate) grant(spaceId, agent, candidate); }}
              />
              {#if mutation.phase === "running" && mutation.at === addAt}<Loading layout="inline" delay={0} />{/if}
            </div>
          {/if}
          {@render failureAt(addAt)}
        </li>
      {/each}
    </ul>
    {#if view.capReached && agentId === null}
      <p class="grants-detail">{t("collaboration.agentGrants.capReached")}</p>
    {/if}
  {/if}
</section>
{/if}

<style>
  .grants-detail { margin: 0; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); line-height: 1.4; overflow-wrap: anywhere; }
  .grants-link { margin-inline-start: 0.25rem; color: var(--foreground); font-weight: 500; text-underline-offset: 2px; }
  .grants-link:hover { text-decoration: underline; }
  .grants-name { min-width: 0; overflow: hidden; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
  .grants-person { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .grant-row { display: flex; min-width: 0; flex-wrap: wrap; align-items: center; gap: 0.25rem 0.5rem; padding-block: 0.2rem; }
  .grant-person { display: grid; min-width: 0; flex: 1 1 7rem; }
  .grant-controls { display: flex; flex: 0 0 auto; align-items: center; gap: 0.25rem; margin-inline-start: auto; }
  .grant-everyone { display: grid; width: 22px; height: 22px; flex: 0 0 auto; place-items: center; border-radius: 9999px; background: var(--muted); color: var(--muted-foreground); }
  .grant-revoke { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--floating-item-radius); color: var(--muted-foreground); }
  .grant-revoke:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .grant-revoke:disabled { opacity: 0.45; }
  @media (pointer: coarse) { .grant-revoke { width: 2.5rem; height: 2.5rem; } }
</style>
