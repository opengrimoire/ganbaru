<script lang="ts">
  import { CollaborationError, makeChannelOpen, type ScopeAccess } from "$lib/api/collaboration";
  import { channelPrivacy, type FixedPrivacyReason } from "$lib/chat/channel-privacy";
  import type { ChatChannelRead } from "$lib/chat/contracts";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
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

  const chat = useChat();
  const { t } = getLocalization();
  const privateConversations = getPrivateConversations();

  const isPrivate = $derived(channel.audience !== "project");
  const view = $derived(privateConversationsView(privateConversations.read(channel.projectId)));
  const privacy = $derived(channelPrivacy(channel, view?.projectShared ?? null, access));

  /** Opening the private channel: running, asked of the computer that keeps the channel, or failed. */
  let opening = $state<{ phase: "idle" } | { phase: "running" } | { phase: "asked" } | { phase: "failed"; message: string }>({ phase: "idle" });

  $effect(() => {
    if (!channel.isDefault && !isPrivate) privateConversations.ensure(channel.projectId);
  });

  function reasonText(reason: FixedPrivacyReason): string {
    switch (reason.kind) {
      case "general": return t("collaboration.privateChat.generalStaysOpen");
      case "settingUp": return t("collaboration.privateChat.settingUp");
      case "notShared": return t("collaboration.privateChat.notShared");
      case "sharedSeparately": return t("collaboration.privateChat.sharedSeparately");
      case "blocked": return t(`collaboration.privateChat.makePrivateBlock.${reason.block}`);
      case "channelBlocked": return t(`collaboration.privateChat.channelBlock.${reason.block}`);
    }
  }

  const hint = $derived.by(() => {
    if (privacy.phase === "fixed") return reasonText(privacy.reason);
    if (isPrivate && opening.phase === "asked") return t("collaboration.privateChat.openAsked");
    return t("collaboration.privateChat.privateHint");
  });

  async function openToProject(): Promise<void> {
    const { id, projectId, name } = channel;
    const confirmed = await requestConfirmation({
      title: t("collaboration.privateChat.openTitle", name),
      message: t("collaboration.privateChat.openMessage"),
      confirmLabel: t("collaboration.privateChat.openConfirm"),
      danger: true,
    });
    if (!confirmed || opening.phase === "running") return;
    opening = { phase: "running" };
    try {
      const opened = await makeChannelOpen(projectId, id);
      // The change is made from here on, so a failed reread must not read as a failed change.
      await chat.channelAgentsChanged(id).catch((cause: unknown) => {
        console.error("Read the opened channel failed", cause);
      });
      opening = { phase: opened ? "idle" : "asked" };
    } catch (cause: unknown) {
      opening = {
        phase: "failed",
        message: cause instanceof CollaborationError
          ? t(`collaboration.share.error.${cause.code}`)
          : chatErrorMessage(cause, t("chatErrors.actions.channelAction")),
      };
    }
  }

  function change(next: boolean): void {
    if (next && privacy.phase === "open") onMakePrivate();
    else if (!next && privacy.phase === "private") void openToProject();
  }
</script>

<ChatPrivateChannelRow
  checked={isPrivate}
  {hint}
  disabled={(privacy.phase !== "open" && privacy.phase !== "private") || opening.phase === "running" || (isPrivate && opening.phase === "asked")}
  busy={opening.phase === "running"}
  onChange={change}
/>
{#if opening.phase === "failed"}<Notice class="text-panel-detail" message={opening.message} />{/if}
