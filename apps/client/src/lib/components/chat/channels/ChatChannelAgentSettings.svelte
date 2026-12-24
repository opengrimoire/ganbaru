<script lang="ts">
  import * as chatApi from "$lib/api/chat";
  import type {
    ChatChannelAgentSettingsRead,
    ChatChannelRead,
    ChatChannelRememberedApprovalRead,
    ChatParticipantId,
  } from "$lib/chat/contracts";
  import { chatAgentBehaviorLine, ownAccessAvailable } from "$lib/chat/agents/channel-access";
  import { summarizeChannelMembers } from "$lib/chat/agents/channel-members";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import ChatAgentScopeSettings, { type ChatAgentScopeValue } from "$lib/components/chat/agents/ChatAgentScopeSettings.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
  import ChatParticipantAvatar from "$lib/components/chat/identity/ChatParticipantAvatar.svelte";
  import ChatPushApprovalsList from "./ChatPushApprovalsList.svelte";
  import ChatRememberedApprovalsList from "./ChatRememberedApprovalsList.svelte";

  type GrantsPanel = typeof import("$lib/components/sharing/AgentGrantsPanel.svelte").default;
  /** The grant editor loads on demand so a phone's Chat closure stays small; its load failure retries in place. */
  type GrantsPanelLoad = { phase: "loading" } | { phase: "ready"; component: GrantsPanel } | { phase: "failed" };

  /**
   * What agents may do in a channel: the access and instructions every agent in it works under, who may ask them for
   * work, and the channel's push and remembered approvals. It is the one place that edits per-channel agent behavior.
   */
  let { channel }: { channel: ChatChannelRead } = $props();

  const chat = useChat();
  const { t } = getLocalization();

  let settings = $state<ChatChannelAgentSettingsRead | null>(null);
  let remembered = $state<ChatChannelRememberedApprovalRead[]>([]);
  let loadError = $state<string | null>(null);
  let request = 0;
  let grantsPanel = $state.raw<GrantsPanelLoad>({ phase: "loading" });
  let shownGrants = $state<ReturnType<GrantsPanel> | null>(null);

  /** Whether every section shows its first answer, so the dialog can show them all at once. */
  export function isComplete(): boolean {
    if (loadError !== null) return true;
    if (settings === null) return false;
    return grantsPanel.phase === "failed" || (shownGrants?.isComplete() ?? false);
  }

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

  function agentName(agentId: ChatParticipantId): string {
    return chat.agents.find((agent) => agent.participant.id === agentId)?.participant.displayName ?? t("chat.organization.agent");
  }

  const channelAgentIds = $derived(new Set<string>(summarizeChannelMembers(channel.memberships).agentIds));
  /** The installed agents that work below the channel's access on this device or not at all, each with the reason. */
  const limitedAgents = $derived((settings?.agents ?? []).flatMap((agent) => (
    !agent.installed || (agent.effective !== null && agent.downgradeReason === null)
      ? []
      : [{ agentId: agent.agentId, line: chatAgentBehaviorLine(t, agent, agentName(agent.agentId)) }]
  )));

  $effect(() => {
    void chat.agentSettingsVersion;
    void channel.memberships;
    void load(channel.id);
  });
</script>

{#snippet agentAvatar(agentId: string)}
  {@const agent = chat.agents.find((entry) => entry.participant.id === agentId)}
  {#if agent}<ChatParticipantAvatar participant={agent.participant} {agent} size={26} />{/if}
{/snippet}

<section class="grid gap-4" aria-label={t("chat.agentAccess.title")}>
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
    {#if limitedAgents.length > 0}
      <ul class="grid gap-1 text-panel-detail text-muted-foreground">
        {#each limitedAgents as limited (limited.agentId)}
          <li class="wrap-anywhere"><span class="font-medium text-foreground" dir="auto">{agentName(limited.agentId)}</span> {limited.line}</li>
        {/each}
      </ul>
    {/if}

    {#if grantsPanel.phase === "ready"}
      <grantsPanel.component bind:this={shownGrants} place={{ kind: "channel", channelId: channel.id }} {channelAgentIds} {agentAvatar} quietWhileLoading />
    {:else if grantsPanel.phase === "failed"}
      <Notice class="text-panel-detail" message={t("collaboration.agentGrants.loadFailed")} onRetry={loadGrantsPanel} copy={false} />
    {/if}

    {#if settings.pushApprovals.length > 0}
      <div class="grid gap-1">
        <span class="section-label">{t("chat.agentAccess.pushApprovals")}</span>
        <ChatPushApprovalsList approvals={settings.pushApprovals} {agentName} onChanged={() => load(channel.id)} />
      </div>
    {/if}

    {#if remembered.length > 0}
      <div class="grid gap-1">
        <span class="section-label">{t("chat.agentAccess.rememberedApprovals")}</span>
        <ChatRememberedApprovalsList approvals={remembered} {agentName} onChanged={() => load(channel.id)} />
      </div>
    {/if}
  {:else}
    <Loading layout="rows" rows={2} label={t("common.loading")} />
  {/if}
</section>

<style>
  .section-label { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; line-height: 1.4; }
</style>
