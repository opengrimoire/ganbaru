<script lang="ts">
  import type { ScopeAccess } from "$lib/api/collaboration";
  import { channelPrivacy, type FixedPrivacyReason } from "$lib/chat/channel-privacy";
  import type { ChatChannelRead } from "$lib/chat/contracts";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getPrivateConversations, privateConversationsView } from "$lib/stores/private-conversations.svelte";
  import ChatPrivateChannelRow from "./ChatPrivateChannelRow.svelte";

  /** The private switch of an existing channel, with the reason when it can't change from here. */
  let {
    channel,
    access,
    onMakePrivate,
  }: {
    channel: ChatChannelRead;
    /** The channel's own access, null until it is read. */
    access: ScopeAccess | null;
    /** Opens the step that picks who stays. */
    onMakePrivate: () => void;
  } = $props();

  const { t } = getLocalization();
  const privateConversations = getPrivateConversations();

  const isPrivate = $derived(channel.audience !== "project");
  const view = $derived(privateConversationsView(privateConversations.read(channel.projectId)));
  const privacy = $derived(channelPrivacy(channel, view?.projectShared ?? null, access));

  $effect(() => {
    if (!channel.isDefault && !isPrivate) privateConversations.ensure(channel.projectId);
  });

  function reasonText(reason: FixedPrivacyReason): string {
    switch (reason.kind) {
      case "general": return t("collaboration.privateChat.generalStaysOpen");
      case "private": return t("collaboration.privateChat.staysPrivate");
      case "notShared": return t("collaboration.privateChat.notShared");
      case "sharedSeparately": return t("collaboration.privateChat.sharedSeparately");
      case "blocked": return t(`collaboration.privateChat.makePrivateBlock.${reason.block}`);
    }
  }

  const hint = $derived(privacy.phase === "fixed" ? reasonText(privacy.reason) : t("collaboration.privateChat.privateHint"));
</script>

<ChatPrivateChannelRow
  checked={isPrivate}
  {hint}
  disabled={privacy.phase !== "open"}
  onChange={(next) => { if (next && privacy.phase === "open") onMakePrivate(); }}
/>
