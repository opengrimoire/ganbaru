<script lang="ts">
  import { onDestroy, type Snippet } from "svelte";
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
  import UnavailableAction from "$lib/components/ui/UnavailableAction.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import SharePersonAvatar from "./SharePersonAvatar.svelte";
  import { keyHue } from "./person-color";

  /**
   * Who may ask this person's agents for work in the shared space a Chat channel or shared item belongs to, and how far
   * each grant reaches. A grant names one person or everyone with access, at Talk, Read, or Ask and never Own; the first
   * grant to an agent publishes it into the space. Every read and change shows its error with a retry in place. A place
   * where nothing can be granted, such as a personal channel, draws nothing.
   */
  let {
    place,
    quietWhileLoading = false,
    agentId = null,
    channelAgentIds = null,
    agentAvatar,
  }: {
    place: AgentAccessPlace;
    /** Shows only this local agent's grants, for a host that lists the agent itself, such as a project's Agents section. */
    agentId?: string | null;
    /** Draws nothing until the first read settles, for a host where most places turn out personal. */
    quietWhileLoading?: boolean;
    /** Lists only these agents and the ones someone may already ask, for a channel that holds some of them. */
    channelAgentIds?: ReadonlySet<string> | null;
    /** Draws the avatar before an agent's name, 26 pixels wide. */
    agentAvatar?: Snippet<[string]>;
  } = $props();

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
  let load = $state.raw<LoadState>({ phase: "loading" });
  let mutation = $state.raw<Mutation>({ phase: "idle" });
  let request = 0;
  /** This device's agents, read once per mount; a collaboration change does not alter them. */
  let localAgents: LocalAgentChoice[] | null = null;
  /** Whether a read of the shown place has settled once, so a retry shows its progress even where the first read stays quiet. */
  let settled = $state(false);

  const view = $derived.by(() => {
    if (load.phase !== "loaded") return null;
    const built = buildAgentGrantsView(load.access, load.local);
    if (built === null) return null;
    return { ...built, agents: built.agents.filter((agent) => {
      if (agentId !== null) return agent.agentId === agentId;
      return channelAgentIds === null || channelAgentIds.has(agent.agentId) || agent.grants.length > 0;
    }) };
  });
  const ceilingOptions = $derived(AGENT_GRANT_CEILINGS.map((ceiling) => ({
    value: ceiling,
    label: t(`chat.agentAccess.levels.${ceiling}`),
    description: t(`chat.agentAccess.descriptions.${ceiling}`),
  })));

  /** Whether the panel shows its first answer, for a host that waits to show everything at once. */
  export function isComplete(): boolean {
    return settled;
  }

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

  function granteeName(grantee: Pick<AgentGrantCandidate, "everyone" | "name">): string {
    if (grantee.everyone) return t("collaboration.agentGrants.everyone");
    return grantee.name ?? t("collaboration.share.unknownPerson");
  }

  function entryStanding(entry: AgentGrantEntry): string | null {
    return entry.status === null || entry.status === "active" ? null : t(`collaboration.agentGrants.standing.${entry.status}`);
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

{#snippet agentControl(spaceId: string, agent: AgentGrantsAgent)}
  {#if mutation.phase === "running" && mutation.at === `${agent.agentId}:add`}<Loading layout="inline" delay={0} />{/if}
  {#if agent.ownerOnly}
    <UnavailableAction class="row-text-action" reason={t("collaboration.agentGrants.ownerOnly")}>{agent.grants.length > 0 ? t("collaboration.agentGrants.paused") : t("collaboration.agentGrants.onlyYou")}</UnavailableAction>
  {:else if agent.candidates.length > 0}
    <Select
      inline
      appearance="quiet"
      class="w-auto shrink-0"
      popoverAlign="end"
      value=""
      triggerLabel={agent.grants.length > 0 ? t("collaboration.agentGrants.allow") : t("collaboration.agentGrants.onlyYou")}
      options={agent.candidates.map((candidate) => ({ value: candidate.grantee, label: granteeName(candidate) }))}
      ariaLabel={t("collaboration.agentGrants.allowLabel", agent.name)}
      showActiveCheck={false}
      disabled={mutation.phase === "running"}
      onChange={(value) => { const candidate = agent.candidates.find((entry) => entry.grantee === value); if (candidate) grant(spaceId, agent, candidate); }}
    />
  {/if}
{/snippet}

{#snippet grantRow(spaceId: string, agent: AgentGrantsAgent, entry: AgentGrantEntry)}
  {@const at = `${agent.agentId}:${entry.key}`}
  {@const name = granteeName(entry)}
  {@const standing = entryStanding(entry)}
  <li>
    <div class="grants-row" data-agent-grant>
      {#if entry.everyone}
        <span class="grant-everyone" aria-hidden="true"><Users size={13} /></span>
      {:else}
        <SharePersonAvatar personKey={entry.requestGrantee} {name} hue={entry.hue} size={22} />
      {/if}
      <span class="grants-name" dir="auto">{name}</span>
      {#if standing !== null}<span class="grants-detail">{standing}</span>{/if}
      <div class="grants-trailing">
        {#if mutation.phase === "running" && mutation.at === at}<Loading layout="inline" delay={0} />{/if}
        {#if entry.editable}
          <Select
            inline
            appearance="quiet"
            class="w-auto shrink-0"
            popoverAlign="end"
            value={entry.ceiling}
            options={ceilingOptions}
            ariaLabel={t("collaboration.agentGrants.ceilingLabel", name, agent.name)}
            disabled={agent.ownerOnly || mutation.phase === "running"}
            onChange={(value) => { const ceiling = readCeiling(value); if (ceiling !== null) setCeiling(spaceId, agent, entry, ceiling); }}
          />
        {/if}
        <button
          type="button"
          class="grant-revoke"
          aria-label={t("collaboration.agentGrants.revoke", name, agent.name)}
          disabled={mutation.phase === "running"}
          onclick={() => revoke(spaceId, agent, entry)}
        ><X size={14} /></button>
      </div>
    </div>
    {@render failureAt(at)}
  </li>
{/snippet}

{#if load.phase === "loading" && !(quietWhileLoading && !settled)}
  <section aria-label={t("collaboration.agentGrants.heading")} aria-busy="true">
    <Loading layout="rows" rows={1} label={t("collaboration.agentGrants.loading")} />
  </section>
{:else if load.phase === "failed"}
  <Notice class="text-panel-detail" message={load.message} onRetry={retryLoad} retryLabel={t("collaboration.share.retry")} copy={false} />
{:else if view !== null && view.agents.length > 0}
  <section class="grid gap-1" aria-label={t("collaboration.agentGrants.heading")} aria-busy={mutation.phase === "running"}>
    {#if agentId === null}<h3 class="grants-heading">{t("collaboration.agentGrants.heading")}</h3>{/if}
    {#if load.phase === "loaded" && load.rereadFailed}
      <Notice class="text-panel-detail" message={t("collaboration.agentGrants.rereadFailed")} onRetry={() => read(place)} retryLabel={t("collaboration.share.retry")} copy={false} />
    {/if}
    <ul class="grid gap-1">
      {#each view.agents as agent (agent.agentId)}
        <li>
          <div class="grants-row">
            {#if agentId === null}
              {@render agentAvatar?.(agent.agentId)}
              <span class="grants-name" dir="auto">{agent.name}</span>
            {:else}
              <span class="grants-heading">{t("collaboration.agentGrants.heading")}</span>
            {/if}
            <div class="grants-trailing">{@render agentControl(view.spaceId, agent)}</div>
          </div>
          {@render failureAt(`${agent.agentId}:add`)}
          {#if agent.grants.length > 0}
            <ul class={[agentId === null && "grants-nested"]}>
              {#each agent.grants as entry (entry.key)}{@render grantRow(view.spaceId, agent, entry)}{/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ul>
    {#if view.capReached && agentId === null}<p class="grants-detail">{t("collaboration.agentGrants.capReached")}</p>{/if}
  </section>
{/if}

<style>
  .grants-heading { margin: 0; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; line-height: 1.4; }
  .grants-row { display: flex; min-width: 0; min-height: 2.25rem; align-items: center; gap: 0.6rem; }
  .grants-nested { padding-inline-start: calc(26px + 0.6rem); }
  .grants-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .grants-detail { margin: 0; flex: 0 1 auto; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); line-height: 1.4; }
  .grants-trailing { display: flex; flex: 0 0 auto; align-items: center; gap: 0.125rem; margin-inline-start: auto; }
  .grant-everyone { display: grid; width: 22px; height: 22px; flex: 0 0 auto; place-items: center; border-radius: 9999px; background: var(--muted); color: var(--muted-foreground); }
  .grant-revoke { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--floating-item-radius); color: var(--muted-foreground); }
  .grant-revoke:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .grant-revoke:disabled { opacity: 0.45; }
  @media (pointer: coarse) { .grant-revoke { width: 2.5rem; height: 2.5rem; } }
</style>
