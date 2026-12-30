<script lang="ts">
  import type { ChatChannelRead } from "$lib/chat/contracts";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getPrivateConversations, privateConversationsView } from "$lib/stores/private-conversations.svelte";
  import ChatPrivateChannelRow from "./ChatPrivateChannelRow.svelte";

  /** Whether an existing channel is private, with the reason it can't change. */
  let { channel }: { channel: ChatChannelRead } = $props();

  const { t } = getLocalization();
  const privateConversations = getPrivateConversations();

  const isPrivate = $derived(channel.audience !== "project");
  const view = $derived(privateConversationsView(privateConversations.read(channel.projectId)));

  $effect(() => {
    if (!channel.isDefault && !isPrivate) privateConversations.ensure(channel.projectId);
  });

  const hint = $derived.by((): string => {
    if (channel.isDefault) return t("collaboration.privateChat.generalStaysOpen");
    if (!isPrivate && view !== null && !view.projectShared) return t("collaboration.privateChat.notShared");
    return t("collaboration.privateChat.setWhenCreated");
  });
</script>

<ChatPrivateChannelRow checked={isPrivate} {hint} disabled onChange={() => undefined} />
