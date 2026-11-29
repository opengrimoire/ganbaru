<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import * as chatApi from "$lib/api/chat";
  import type {
    ChatAgentResolvedAccessRead,
    ChatAiAgentRead,
    ChatChannelAgentSettingsRead,
    ChatChannelMembershipRemovalPreview,
    ChatChannelRead,
    ChatChannelRememberedApprovalRead,
    ChatParticipantId,
    ProviderModelCatalog,
  } from "$lib/chat/contracts";
  import { selectedEffortLabel } from "$lib/chat/agents/agent-roster";
  import { chatAgentBehaviorLine, chatAgentDefaultModelName, ownAccessAvailable } from "$lib/chat/agents/channel-access";
  import { formatModelDisplayName } from "$lib/chat/composer/model-company";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import ChatAgentScopeSettings, { type ChatAgentScopeValue } from "$lib/components/chat/agents/ChatAgentScopeSettings.svelte";
  import ChatParticipantAvatar from "$lib/components/chat/identity/ChatParticipantAvatar.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
  import { portal } from "$lib/utils/portal";
  import ChatPushApprovalsList from "./ChatPushApprovalsList.svelte";
  import ChatRememberedApprovalsList from "./ChatRememberedApprovalsList.svelte";

  type GrantsPanel = typeof import("$lib/components/sharing/AgentGrantsPanel.svelte").default;
  /** The grant editor loads on demand so a phone's Chat closure stays small; its load failure retries in place. */
  type GrantsPanelLoad = { phase: "loading" } | { phase: "ready"; component: GrantsPanel } | { phase: "failed" };

  /**
   * The Agents section of a channel's details: the access and instructions every agent in the channel works
   * under, each agent with what it does on this device and the model it runs, and the channel's push and remembered approvals. It is
   * the one place that edits per-channel agent behavior.
   */
  let { channel }: { channel: ChatChannelRead } = $props();

  /** One agent row: the agent record joined with what it resolves to in this channel. */
  interface AgentRow {
    agent: ChatAiAgentRead;
    resolved: ChatAgentResolvedAccessRead;
    behavior: string;
    modelLabel: string;
  }

  const AVATAR_SIZE = 26;
  const chat = useChat();
  const { t } = getLocalization();

  let settings = $state<ChatChannelAgentSettingsRead | null>(null);
  let remembered = $state<ChatChannelRememberedApprovalRead[]>([]);
  let loadError = $state<string | null>(null);
  let rowError = $state<string | null>(null);
  let busyAgentId = $state<ChatParticipantId | null>(null);
  let removal = $state<{ agent: ChatAiAgentRead; preview: ChatChannelMembershipRemovalPreview } | null>(null);
  let request = 0;
  let grantsPanel = $state.raw<GrantsPanelLoad>({ phase: "loading" });

  function loadGrantsPanel(): void {
    grantsPanel = { phase: "loading" };
    import("$lib/components/sharing/AgentGrantsPanel.svelte").then(
      (module) => { grantsPanel = { phase: "ready", component: module.default }; },
      (error: unknown) => {
        console.error("Load the agent grants panel failed", error);
        grantsPanel = { phase: "failed" };
      },
    );
  }
  loadGrantsPanel();

  const rows = $derived.by((): AgentRow[] => {
    const current = settings;
    if (!current) return [];
    return current.agents.flatMap((resolved) => {
      const agent = chat.agents.find((entry) => entry.participant.id === resolved.agentId);
      if (!agent) return [];
      const catalog = chat.settings?.providerInstances.find((provider) => (
        provider.configuration.instanceId === agent.localProviderInstanceId
      ))?.modelCatalog ?? null;
      const behavior = chatAgentBehaviorLine(t, resolved, agent.participant.displayName);
      return [{ agent, resolved, behavior, modelLabel: modelLabel(agent, catalog) }];
    });
  });

  /** What an agent runs: a line agent the newest model of its line, any other agent its own model and effort. */
  function modelLabel(agent: ChatAiAgentRead, catalog: ProviderModelCatalog | null): string {
    if (agent.agentKind === "line") return t("chat.agentAccess.newestOfLine", agent.participant.displayName);
    const modelName = formatModelDisplayName(chatAgentDefaultModelName(t, agent.latestPolicy, catalog));
    const model = catalog?.models.find((entry) => entry.id === agent.latestPolicy?.modelId);
    const effort = model ? selectedEffortLabel(agent.latestPolicy?.modelOptions ?? [], model.options) : null;
    return effort ? t("chat.agentAccess.fixedModelEffort", modelName, effort) : t("chat.agentAccess.fixedModel", modelName);
  }

  async function load(channelId: string): Promise<void> {
    const current = ++request;
    try {
      const [read, rememberedRead] = await Promise.all([
        chatApi.readChatChannelAgentSettings(channelId),
        chatApi.listChatRememberedApprovals(channelId),
      ]);
      if (current !== request) return;
      settings = read;
      remembered = rememberedRead;
      loadError = null;
    } catch (cause: unknown) {
      if (current === request) loadError = chatErrorMessage(cause, t("chat.agentAccess.loadFailed"));
    }
  }

  /** Applies a fresh settings read a command returned and tells other views of the channel to reread. */
  function accept(read: ChatChannelAgentSettingsRead): void {
    request += 1;
    settings = read;
    chat.agentSettingsChanged(read.channelId);
  }

  async function saveScope(value: ChatAgentScopeValue): Promise<void> {
    const current = settings;
    if (!current) return;
    try {
      accept(await chatApi.updateChatChannelAgentSettings({
        channelId: current.channelId,
        access: value.access,
        instructions: value.instructions,
        expectedRevision: current.revision,
      }));
    } catch (cause: unknown) {
      await load(current.channelId);
      throw cause;
    }
  }

  async function runForAgent(agentId: ChatParticipantId, action: () => Promise<void>): Promise<void> {
    if (busyAgentId) return;
    busyAgentId = agentId;
    rowError = null;
    try {
      await action();
    } catch (cause: unknown) {
      rowError = chatErrorMessage(cause, t("chat.agentAccess.saveFailed"));
      await load(channel.id);
    } finally {
      busyAgentId = null;
    }
  }

  function requestRemoval(agent: ChatAiAgentRead): void {
    void runForAgent(agent.participant.id, async () => {
      const preview = await chatApi.previewChatChannelMembershipRemoval({ agentId: agent.participant.id, channelId: channel.id });
      if (preview.willRevokeActiveWork) removal = { agent, preview };
      else await remove(agent.participant.id);
    });
  }

  async function remove(agentId: ChatParticipantId): Promise<void> {
    accept(await chatApi.removeChatChannelAgent({ channelId: channel.id, agentId }));
    await chat.channelAgentsChanged(channel.id);
  }

  function confirmRemoval(): void {
    const pending = removal;
    removal = null;
    if (pending) void runForAgent(pending.agent.participant.id, () => remove(pending.agent.participant.id));
  }

  function agentName(agentId: ChatParticipantId): string {
    return chat.agents.find((agent) => agent.participant.id === agentId)?.participant.displayName ?? t("chat.organization.agent");
  }

  $effect(() => {
    void chat.agentSettingsVersion;
    void channel.memberships;
    void load(channel.id);
  });
</script>

<section class="grid gap-3 px-2 pt-1 pb-2" aria-label={t("chat.agentAccess.title")}>
  {#if loadError}
    <Notice class="text-panel-detail" message={loadError} onRetry={() => load(channel.id)} copy={false} />
  {:else if settings}
    <ChatAgentScopeSettings
      access={settings.access}
      effective={settings.effective}
      instructions={settings.instructions}
      ownAvailable={ownAccessAvailable(settings.agents)}
      idPrefix={`channel-${settings.channelId}`}
      onSave={saveScope}
    />

    {#if rows.length === 0}
      <p class="section-detail">{t("chat.agentAccess.noAgents")}</p>
    {:else}
      <ul class="grid gap-1">
        {#each rows as row (row.agent.participant.id)}
          <li class="agent-row">
            <ChatParticipantAvatar participant={row.agent.participant} agent={row.agent} size={AVATAR_SIZE} />
            <div class="grid min-w-0 flex-1 gap-1">
              <div class="flex min-w-0 items-center gap-1">
                <span class="agent-name" dir="auto">{row.agent.participant.displayName}</span>
                <button
                  type="button"
                  class="agent-remove"
                  aria-label={t("chat.organization.removeAgent", row.agent.participant.displayName)}
                  disabled={busyAgentId !== null}
                  onclick={() => requestRemoval(row.agent)}
                ><X size={14} /></button>
              </div>
              <p class="section-detail">{row.behavior}</p>
              <p class="section-detail">{row.modelLabel}</p>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
    {#if rowError}<Notice class="text-panel-detail" message={rowError} copy={false} />{/if}

    {#if grantsPanel.phase === "ready"}
      <grantsPanel.component place={{ kind: "channel", channelId: channel.id }} headingClass="text-panel-detail font-medium text-muted-foreground" quietWhileLoading />
    {:else if grantsPanel.phase === "failed"}
      <Notice class="text-panel-detail" message={t("collaboration.agentGrants.loadFailed")} onRetry={loadGrantsPanel} copy={false} />
    {/if}

    {#if settings.pushApprovals.length > 0}
      <div class="grid gap-1">
        <span class="section-label">{t("chat.agentAccess.pushApprovals")}</span>
        <p class="section-detail">{t("chat.agentAccess.pushApprovalsHint")}</p>
        <ChatPushApprovalsList approvals={settings.pushApprovals} {agentName} onChanged={() => load(channel.id)} />
      </div>
    {/if}

    {#if remembered.length > 0}
      <div class="grid gap-1">
        <span class="section-label">{t("chat.agentAccess.rememberedApprovals")}</span>
        <p class="section-detail">{t("chat.agentAccess.rememberedApprovalsHint")}</p>
        <ChatRememberedApprovalsList approvals={remembered} {agentName} onChanged={() => load(channel.id)} />
      </div>
    {/if}
  {/if}
</section>

{#if removal}
  <div class="contents" use:portal>
    <ConfirmDialog
      title={t("chat.organization.removeAgentTitle", removal.agent.participant.displayName)}
      message={t("chat.organization.removeAgentImpact", removal.preview.activeAssignmentCount, removal.preview.activeAuthorizationCount)}
      confirmLabel={t("chat.organization.removeAgentConfirm")}
      cancelLabel={t("common.cancel")}
      onConfirm={confirmRemoval}
      onCancel={() => { removal = null; }}
    />
  </div>
{/if}

<style>
  .section-label { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; line-height: 1.4; }
  .section-detail { margin: 0; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); line-height: 1.4; overflow-wrap: anywhere; }
  .agent-row { display: flex; align-items: flex-start; gap: 0.6rem; padding-block: 0.25rem; }
  .agent-name { min-width: 0; flex: 1; overflow: hidden; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
  .agent-remove { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--floating-item-radius); color: var(--muted-foreground); }
  .agent-remove:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .agent-remove:disabled { opacity: 0.45; }
  @media (pointer: coarse) { .agent-remove { width: 2.5rem; height: 2.5rem; } }
</style>
