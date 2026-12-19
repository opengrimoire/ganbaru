<script lang="ts">
  import { untrack } from "svelte";
  import type { ChannelSuccessor, SoleAdminChannel } from "$lib/api/collaboration";
  import { channelsWithoutSuccessors, successorOptions, successorsForLeave, type SuccessorPicks } from "$lib/chat/channel-admins";
  import ContactsDialog from "$lib/components/contacts/ContactsDialog.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /**
   * Asks the person leaving a shared project to name the next admin of each private channel in it they are the last
   * admin of, a project member outside the channel included. Leaving stays off while a channel has nobody to name.
   */
  let {
    title,
    blockers,
    onLeave,
    onClose,
  }: {
    /** The project being left. */
    title: string;
    blockers: readonly SoleAdminChannel[];
    onLeave: (successors: ChannelSuccessor[]) => void;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  let picks = $state<SuccessorPicks>(untrack(() => Object.fromEntries(blockers.flatMap((blocker) => { const first = successorOptions(blocker)[0]; return first ? [[blocker.channelId, first.personKey]] : []; }))));
  const successors = $derived(successorsForLeave(blockers, picks));
  const empty = $derived(new Set(channelsWithoutSuccessors(blockers).map((blocker) => blocker.channelId)));

  function channelName(blocker: SoleAdminChannel): string {
    return blocker.name === null ? t("collaboration.inbox.row.unnamedChannel") : `#${blocker.name}`;
  }

  function leave(): void {
    if (successors !== null) onLeave(successors);
  }
</script>

<ContactsDialog
  title={t("collaboration.inbox.row.confirmLeave", title)}
  description={t("collaboration.inbox.row.nameNextAdmins")}
  cancelLabel={t("common.cancel")}
  confirmLabel={t("collaboration.inbox.row.leave")}
  confirmDisabled={successors === null}
  onConfirm={leave}
  {onClose}
>
  <div class="flex flex-col gap-3">
    {#each blockers as blocker (blocker.channelId)}
      <div class="flex flex-col gap-1">
        <span class="text-panel-detail text-muted-foreground">{channelName(blocker)}</span>
        {#if empty.has(blocker.channelId)}
          <p class="text-panel-detail">{t("chat.organization.noNextAdmin")}</p>
        {:else}
          <Select
            inline
            class="w-full"
            value={picks[blocker.channelId] ?? ""}
            options={successorOptions(blocker).map((person) => ({ value: person.personKey, label: person.name ?? t("chat.organization.unknownPerson") }))}
            ariaLabel={t("chat.organization.nextAdmin")}
            onChange={(value) => { picks = { ...picks, [blocker.channelId]: value }; }}
          />
        {/if}
      </div>
    {/each}
  </div>
</ContactsDialog>
