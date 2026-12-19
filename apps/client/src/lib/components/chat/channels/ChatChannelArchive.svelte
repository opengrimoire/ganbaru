<script lang="ts">
  import Archive from "@lucide/svelte/icons/archive";
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Hash from "@lucide/svelte/icons/hash";
  import Search from "@lucide/svelte/icons/search";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import type { ChatChannelRead } from "$lib/chat/contracts";
  import { formatDateTime } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { useChat } from "$lib/stores/chat.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";

  const localization = getLocalization();
  const { t } = localization;
  const chat = useChat();
  let query = $state("");
  /** Channels whose restore or delete is in flight; each action removes only its own entry. */
  let busyIds = $state.raw<ReadonlySet<string>>(new Set());
  let error = $state<string | null>(null);
  /** The channel whose delete waits for confirmation. */
  let deleting = $state.raw<ChatChannelRead | null>(null);
  const filteredChannels = $derived(chat.archivedChannels.filter((channel) => {
    const normalized = query.trim().toLocaleLowerCase();
    return !normalized
      || channel.name.toLocaleLowerCase().includes(normalized)
      || channel.topic.toLocaleLowerCase().includes(normalized);
  }));

  /**
   * Runs one action on an archived channel, keeping its buttons busy until that action settles.
   *
   * @param channel The archived channel.
   * @param action Restores or deletes it.
   */
  async function run(channel: ChatChannelRead, action: (channel: ChatChannelRead) => Promise<void>): Promise<void> {
    if (busyIds.has(channel.id)) return;
    busyIds = new Set([...busyIds, channel.id]);
    error = null;
    try {
      await action(channel);
    } catch (cause: unknown) {
      error = chatErrorMessage(cause, t("chatErrors.actions.channelAction"));
    } finally {
      const remaining = new Set(busyIds);
      remaining.delete(channel.id);
      busyIds = remaining;
    }
  }

  function confirmDelete(): void {
    const channel = deleting;
    deleting = null;
    if (channel) void run(channel, (target) => chat.deleteChannel(target));
  }
</script>

<section class="flex min-w-0 flex-1 flex-col overflow-hidden">
  <div class="flex shrink-0 items-center gap-2 border-b border-border px-4 py-3 sm:px-6">
    <button type="button" class="rounded-md p-1.5 text-muted-foreground hover:bg-accent hover:text-foreground" aria-label={t("chat.channels.backToChannel")} onclick={() => void chat.closeChannelArchive()}><ArrowLeft size={16} /></button>
    <Archive size={16} class="text-muted-foreground" />
    <h2 class="min-w-0 flex-1 truncate text-[1.05rem] font-semibold">{t("chat.channels.archive")}</h2>
  </div>
  <div class="shrink-0 px-4 py-3 sm:px-6">
    <label class="field flex max-w-xl items-center gap-1.5 px-2 py-1.5"><Search size={16} class="text-muted-foreground" /><input class="field-bare text-[0.866667rem]" type="search" bind:value={query} placeholder={t("chat.channels.searchArchive")} aria-label={t("chat.channels.searchArchive")} /></label>
  </div>
  <div class="min-h-0 flex-1 overflow-auto px-4 pb-5 sm:px-6">
    {#if error}<Notice class="py-2 text-sm" message={error} />{/if}
    {#if chat.archivedChannelsLoading}
      <Loading layout="rows" rows={3} class="max-w-3xl py-2" />
    {:else if chat.archivedChannelsError}
      <Notice class="py-2 text-sm" message={chat.archivedChannelsError} />
    {:else if filteredChannels.length === 0}
      <p class="py-2 text-sm text-muted-foreground">{query.trim() ? t("chat.channels.noArchiveResults") : t("chat.channels.emptyArchive")}</p>
    {:else}
      <div class="flex max-w-3xl flex-col gap-1">
        {#each filteredChannels as channel (channel.id)}
          <div class="flex min-w-0 flex-wrap items-start gap-3 rounded-md px-2 py-2 hover:bg-accent/70">
            <Hash size={16} class="mt-0.5 shrink-0 text-muted-foreground" />
            <div class="min-w-32 flex-1"><div class="truncate text-sm font-medium">{channel.name}</div><div class="mt-0.5 truncate text-xs text-muted-foreground">{channel.topic || t("chat.channels.noTopic")} · {formatDateTime(localization.locale, Date.parse(channel.archivedAt ?? channel.updatedAt), { dateStyle: "medium", timeStyle: "short" })}</div></div>
            <div class="flex shrink-0 flex-wrap items-center gap-1.5">
              <button type="button" class="flex items-center gap-1.5 rounded-md border border-border bg-background px-2 py-1.5 text-xs hover:bg-accent disabled:opacity-60" disabled={busyIds.has(channel.id)} onclick={() => void run(channel, (target) => chat.restoreChannel(target))}><ArchiveRestore size={15} />{t("chat.restore")}</button>
              {#if !channel.isDefault && channel.audience === "project"}
                <button type="button" class="flex items-center gap-1.5 rounded-md border border-border bg-background px-2 py-1.5 text-xs text-destructive hover:bg-destructive/10 disabled:opacity-60" disabled={busyIds.has(channel.id)} onclick={() => { deleting = channel; }}><Trash2 size={15} />{t("common.delete")}</button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</section>

{#if deleting}
  <ConfirmDialog
    title={t("chat.channels.deleteConfirmTitle", deleting.name)}
    message={t("chat.channels.deleteConfirmMessage")}
    confirmLabel={t("chat.channels.deleteConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={confirmDelete}
    onCancel={() => { deleting = null; }}
  />
{/if}
