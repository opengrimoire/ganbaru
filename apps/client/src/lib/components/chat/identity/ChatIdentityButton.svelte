<script lang="ts">
  import Settings from "@lucide/svelte/icons/settings";
  import Zap from "@lucide/svelte/icons/zap";
  import * as chatApi from "$lib/api/chat";
  import type { ChatInteractionStateRead, ChatParticipantRead, ChatThreadId } from "$lib/chat/contracts";
  import { composerMeterRead, type ComposerUsage } from "$lib/chat/composer/composer-meter";
  import { formatNumber } from "$lib/i18n/formatters";
  import { chatParticipantDisplayName } from "$lib/chat/agents/participant-display";
  import { agentCardStatus } from "$lib/chat/agents/agent-card-status";
  import type { ChatModelParticipant } from "$lib/chat/agents/participant-identity";
  import { compactModelOptionLabel } from "$lib/chat/composer/model-picker-model";
  import { shortModelName } from "$lib/chat/models/model-lines";
  import { agentExecutionSummary } from "$lib/chat/agents/execution-summary";
  import { chatAgentModelParticipant } from "$lib/chat/agents/identity";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import ChatModelAvatar from "./ChatModelAvatar.svelte";
  import ChatParticipantAvatar from "./ChatParticipantAvatar.svelte";
  import ProviderPlanLimits from "./ProviderPlanLimits.svelte";

  import ChatIdentityPopover, { type IdentityPresentation } from "./ChatIdentityPopover.svelte";

  let {
    participant = null,
    model = null,
    presentation,
    triggerLabel = null,
    currentResponseSettings = false,
    size = 34,
    shape = "default",
    usageThreadId = null,
    usage = null,
  }: {
    participant?: ChatParticipantRead | null;
    /**
     * Context usage the card shows when it reads none from a provider thread, such as a run a phone reads from the
     * desktop that executes it.
     */
    usage?: ComposerUsage | null;
    model?: ChatModelParticipant | null;
    presentation: IdentityPresentation;
    triggerLabel?: string | null;
    currentResponseSettings?: boolean;
    size?: number;
    shape?: "default" | "compact";
    /** Provider thread whose context usage the card shows while open, or `null` to show no usage. */
    usageThreadId?: ChatThreadId | null;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const chat = useChat();
  const preferences = getPreferences();
  const settings = getSettingsLauncher();
  const agent = $derived(participant?.kind === "ai_agent"
    ? chat.agentIdentities.find((entry) => entry.participant.id === participant.id) ?? null
    : null);
  const agentModel = $derived(participant?.kind === "ai_agent"
    ? chatAgentModelParticipant(participant.id, chat.agentIdentities, chat.settings)
    : null);
  const agentProvider = $derived(agent?.localProviderInstanceId
    ? chat.settings?.providerInstances.find((entry) => (
      entry.configuration.instanceId === agent.localProviderInstanceId
    )) ?? null
    : null);
  /** Whether the agent can take work, with the catalog and plan limits of the provider that would run it. */
  const cardStatus = $derived(agentCardStatus(agent, agentProvider, Boolean(participant?.archivedAt)));
  /** The provider whose plan limits the card shows: the agent's, or the one serving the model. */
  const cardProvider = $derived(agentProvider ?? (model
    ? chat.settings?.providerInstances.find((entry) => entry.configuration.familyId === model.providerFamilyId) ?? null
    : null));
  /** The plan limits the card shows: this device's provider, or what an enrolled desktop shares for the agent. */
  const planLimitsSource = $derived(cardProvider
    ?? (participant?.kind === "ai_agent" && cardStatus.usageLimits ? { usageLimits: cardStatus.usageLimits } : null));
  const displayName = $derived(participant
    ? chatParticipantDisplayName(
      participant,
      preferences.profileDisplayName,
      t("chat.timeline.you"),
    )
    : model?.displayName ?? "");
  /** The user's full name from their profile, shown under the display name on their own card. */
  const localFullName = $derived(preferences.profileFullName.trim());
  const visibleTriggerLabel = $derived(triggerLabel
    ?? (presentation === "mention" ? `@${displayName}` : displayName));
  const cardModel = $derived(agentModel ?? model);
  const cardReasoning = $derived(agentReasoning() ?? cardModel?.defaultReasoning ?? null);
  const formattedModelName = $derived(cardModel
    ? shortModelName(cardModel.providerFamilyId, { id: cardModel.modelId ?? "", displayName: cardModel.displayName })
    : null);
  const formattedReasoning = $derived(cardReasoning
    ? compactModelOptionLabel(
        cardReasoning,
        cardModel?.providerFamilyId ?? null,
        t("chat.composer.light"),
        t("chat.composer.extraHigh"),
      )
    : null);
  const fastEnabled = $derived.by(() => {
    const policy = agent?.latestPolicy;
    if (!policy) return false;
    const modelDefinition = cardStatus.models.find((candidate) => (
      candidate.id === policy.modelId
    )) ?? null;
    return agentExecutionSummary(policy.modelOptions, modelDefinition).speed === "fast";
  });
  let usageState = $state<ChatInteractionStateRead | null>(null);
  let usageReadFailed = $state(false);
  let usageRequest = 0;
  /** Whether a hover preview is counting down, so context usage can load before the card opens. */
  let previewPending = $state(false);
  /** Whether the identity card shows. */
  let open = $state(false);
  const usageWanted = $derived(open || previewPending);
  /** Usage given with the card, shown only when no provider thread is read. */
  const givenUsage = $derived(usageThreadId ? null : usage);
  const usageMeter = $derived(usageState
    ? composerMeterRead(usageState.usage, usageState.rateLimitStatus).meter
    : givenUsage ? composerMeterRead(givenUsage, null).meter : null);

  $effect(() => {
    const threadId = usageWanted ? usageThreadId : null;
    const request = ++usageRequest;
    usageState = null;
    usageReadFailed = false;
    if (!threadId) return;
    chatApi.readChatInteractionState(threadId)
      .then((read) => { if (request === usageRequest) usageState = read; })
      .catch(() => {
        // Context usage is advisory, so a failed read only says it is unavailable.
        if (request === usageRequest) usageReadFailed = true;
      });
  });

  $effect(() => {
    if (open && cardProvider) chat.refreshStaleProviderLimits(cardProvider);
  });

  function agentStatus(): string {
    switch (cardStatus.availability) {
      case "archived": return t("chat.organization.archivedParticipant");
      case "needs_setup": return t("chat.organization.needsSetup");
      case "no_enrolled_desktop": return t("chat.organization.unavailableOnEnrolledDesktops");
      case "available": return t("chat.organization.availableParticipant");
    }
  }

  function agentReasoning(): string | null {
    const policy = agent?.latestPolicy;
    const selectedValue = policy?.modelOptions.find((option) => /effort|reasoning/iu.test(option.key))?.value;
    const value = typeof selectedValue === "string"
      ? selectedValue
      : selectedValue?.kind === "choice" ? selectedValue.value : null;
    if (!value) return agentModel?.defaultReasoning ?? null;
    const modelDefinition = cardStatus.models.find((candidate) => (
      candidate.id === policy?.modelId
    ));
    const optionDefinition = modelDefinition?.options.find((option) => (
      option.kind === "choice" && /effort|reasoning/iu.test(`${option.key} ${option.label}`)
    ));
    if (optionDefinition?.kind !== "choice") return value;
    return optionDefinition.options.find((option) => option.value === value)?.label ?? value;
  }

  /** One line of context usage: the share used with the token counts, or the bare count when the window is unknown. */
  function contextUsageLabel(): string {
    if (!usageMeter) return t("chat.composer.contextUnavailable");
    const used = formatNumber(localization.locale, usageMeter.usedTokens);
    if (usageMeter.maximumTokens === null) return t("chat.composer.contextUnknown", used);
    const maximum = formatNumber(localization.locale, usageMeter.maximumTokens, { notation: "compact" });
    return usageMeter.ratio === null
      ? t("chat.composer.contextUsed", used, maximum)
      : t("chat.composer.contextSummary", contextPercentage(usageMeter.ratio), used, maximum);
  }

  function contextPercentage(value: number): string {
    return formatNumber(localization.locale, value * 100, { maximumFractionDigits: 0 });
  }

  /** Closes the card with `close` and opens the settings of the identity. */
  function openIdentitySettings(close: () => void): void {
    close();
    if (participant?.kind === "local_user") {
      settings.open("profile");
      return;
    }
    if (participant?.kind === "ai_agent") {
      settings.open("agents");
    }
  }
</script>

<ChatIdentityPopover
  {presentation}
  triggerAriaLabel={presentation === "avatar" ? t("chat.organization.identityDetailsFor", visibleTriggerLabel) : undefined}
  cardLabel={t("chat.organization.identityDetailsFor", displayName)}
  bind:open
  bind:previewPending
>
  {#snippet trigger()}
    {#if presentation === "avatar"}
      {#if participant}<ChatParticipantAvatar {participant} {size} {shape} />
      {:else if model}<ChatModelAvatar familyId={model.company.iconFamilyId} label={model.company.name} {size} />{/if}
    {:else}{visibleTriggerLabel}{/if}
  {/snippet}
  {#snippet card(close)}
    <div class="identity-header">
      {#if participant}<ChatParticipantAvatar {participant} size={40} />
      {:else if model}<ChatModelAvatar familyId={model.company.iconFamilyId} label={model.company.name} size={40} />{/if}
      <div class="identity-heading">
        <div class="identity-name-line">
          <strong>{participant?.kind === "local_user" && preferences.profileDisplayName.trim() ? `${displayName} ${t("chat.organization.youSuffix")}` : displayName}</strong>
          {#if participant?.kind === "ai_agent"}
            <span
              class="identity-status-dot"
              class:available={cardStatus.availability === "available"}
              role="img"
              aria-label={agentStatus()}
            ></span>
          {/if}
        </div>
        {#if participant?.kind === "local_user"}
          {#if localFullName && localFullName !== displayName}<small>{localFullName}</small>{/if}
        {/if}
      </div>
    </div>

    {#if participant?.kind !== "local_user"}<div class="identity-body">
      {#if cardModel}
        <div class="identity-settings-summary">
          <span class="identity-settings-label">{currentResponseSettings ? t("chat.organization.currentResponseSettings") : t("chat.organization.defaultSettings")}</span>
          <div class="identity-model-row">
            {#if fastEnabled}<span class="identity-fast-indicator" aria-label={t("chat.composer.fastEnabled")}><Zap size={13} fill="currentColor" /></span>{/if}
            <span class="identity-model-name">{formattedModelName}</span>
            {#if formattedReasoning}<span class="identity-effort-name">{formattedReasoning}</span>{/if}
          </div>
        </div>
      {:else}
        <p class="identity-description">{t("chat.organization.collaboratorIdentity")}</p>
      {/if}
      {#if usageThreadId || givenUsage}
        <div class="identity-context" data-identity-context aria-busy={(Boolean(usageThreadId) && !usageState && !usageReadFailed) || undefined}>
          <span class="identity-settings-label">{t("chat.composer.contextWindow")}</span>
          {#if usageState || givenUsage}
            {#if usageMeter}<span>{contextUsageLabel()}</span>{:else}<small>{contextUsageLabel()}</small>{/if}
            {#if usageState?.automaticCompactionReported || usageMeter?.warning}<small>{t("chat.composer.contextCompaction")}</small>{/if}
          {:else if usageReadFailed}<small>{t("chat.composer.contextUnavailable")}</small>
          {:else}<span class="identity-context-pending">{t("common.loading")}</span>{/if}
        </div>
      {/if}
      {#if planLimitsSource}<ProviderPlanLimits provider={planLimitsSource} />{/if}
    </div>{/if}

    {#if participant?.kind === "local_user" || participant?.kind === "ai_agent"}
      <footer>
        <button type="button" onclick={() => openIdentitySettings(close)}><Settings size={13} />{participant.kind === "local_user" ? t("chat.organization.openProfileSettings") : t("chat.organization.openAgentSettings")}</button>
      </footer>
    {/if}
  {/snippet}
</ChatIdentityPopover>

<style>
  .identity-status-dot { width:0.42rem; height:0.42rem; flex:0 0 auto; border-radius:999px; background:var(--status-tentative); }
  .identity-status-dot.available { background:var(--action-confirm-signal); }
  .identity-settings-summary { display:grid; min-width:0; gap:0.18rem; }
  .identity-settings-label { color:var(--muted-foreground); font-size:var(--panel-detail-font-size); }
  .identity-model-row { display:flex; min-width:0; align-items:center; gap:0.3rem; color:var(--foreground); font-size:var(--panel-font-size); }
  .identity-fast-indicator { display:grid; flex:0 0 auto; place-items:center; }
  .identity-model-name { overflow:hidden; min-width:0; text-overflow:ellipsis; white-space:nowrap; }
  .identity-effort-name { flex:0 0 auto; }
  .identity-context { display:grid; min-width:0; gap:0.22rem; font-size:var(--panel-font-size); }
  .identity-context small { color:var(--muted-foreground); font-size:var(--panel-detail-font-size); }
  .identity-context-pending { color:var(--muted-foreground); }
</style>
