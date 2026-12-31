<script lang="ts">
  import type { ChatAiAgentRead } from "$lib/chat/contracts";
  import BotXIcon from "$lib/components/ui/BotXIcon.svelte";
  import HelpMark from "$lib/components/ui/HelpMark.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getChat } from "$lib/stores/chat.svelte";

  /**
   * The marks after an agent's name where agents are listed or added: a question mark on an agent that follows the
   * newest model of its line, and a crossed bot on one whose account does not offer its model.
   */
  let { agent }: { agent: Pick<ChatAiAgentRead, "agentKind" | "participant"> } = $props();

  const { t } = getLocalization();
  const chat = getChat();
</script>

{#if agent.agentKind === "line"}<HelpMark text={t("settings.agents.roster.latest")} />{/if}
{#if chat.agentsWithoutModel.has(agent.participant.id)}<HelpMark text={t("chat.organization.modelNotOnAccount")} icon={BotXIcon} />{/if}
