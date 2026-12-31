<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { CollaborationError, makeChannelPrivate } from "$lib/api/collaboration";
  import type { ChatChannelRead } from "$lib/chat/contracts";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import type { PrivateSetupReport } from "$lib/chat/private-conversations";
  import type { PickablePerson } from "$lib/components/contacts/model";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
  import ChatPrivatePeople from "./ChatPrivatePeople.svelte";

  /** The step that makes an open channel private: who stays, and what the people left out keep. */
  let {
    channel,
    running = $bindable(false),
    onCancel,
    onDone,
  }: {
    channel: ChatChannelRead;
    /** Whether the change is running, which must finish before the dialog closes. */
    running?: boolean;
    onCancel: () => void;
    /** Reports the private channel, with the people its setup could not add yet. */
    onDone: (setup: PrivateSetupReport) => void;
  } = $props();

  const chat = useChat();
  const { t } = getLocalization();

  let staying = $state.raw<readonly PickablePerson[]>([]);
  let error = $state<string | null>(null);

  export async function submit(): Promise<void> {
    if (running) return;
    running = true;
    error = null;
    try {
      const { id, projectId } = channel;
      const settled = await makeChannelPrivate(projectId, id, staying.map((person) => person.personKey));
      // The channel is private from here on, so a failed reread must not read as a failed change.
      await chat.channelAgentsChanged(id).catch((cause: unknown) => {
        console.error("Read the channel made private failed", cause);
      });
      onDone({ conversationId: settled.conversationId, notAdded: settled.notAdded, stopped: settled.stopped });
    } catch (cause: unknown) {
      error = cause instanceof CollaborationError
        ? t(`collaboration.share.error.${cause.code}`)
        : chatErrorMessage(cause, t("chatErrors.actions.channelAction"));
    } finally {
      running = false;
    }
  }
</script>

<div class="flex min-h-0 flex-col gap-4 overflow-y-auto px-5 py-3 text-panel" data-make-private-step>
  <ChatPrivatePeople projectId={channel.projectId} bind:people={staying} disabled={running} />
  <ul class="grid list-disc gap-1 pl-4 text-panel-detail text-muted-foreground">
    <li>{t("collaboration.privateChat.leftOutKeep")}</li>
    <li>{t("collaboration.privateChat.noLaterPeople")}</li>
  </ul>
  {#if error}<Notice class="text-panel-detail" message={error} />{/if}
</div>
<footer class="flex justify-end gap-2 px-5 pt-2 pb-4">
  <button type="button" class="chat-secondary-button" disabled={running} onclick={onCancel}>{t("common.cancel")}</button>
  <button type="submit" class="chat-primary-button" disabled={running} data-make-private>{#if running}<LoaderCircle size={14} class="animate-spin" />{/if}{t("collaboration.privateChat.makePrivate")}</button>
</footer>
