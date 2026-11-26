<!--
  @component
  The "Shared with me" section of a sidebar: items others share with the person, then invitations still joining. It
  renders nothing while there is nothing to list, and a failed read shows its error with a retry in its place.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import FileText from "@lucide/svelte/icons/file-text";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderKanban from "@lucide/svelte/icons/folder-kanban";
  import Hash from "@lucide/svelte/icons/hash";
  import MessagesSquare from "@lucide/svelte/icons/messages-square";
  import type { SharedScopeKind } from "$lib/api/collaboration";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitations } from "$lib/stores/invitations.svelte";
  import { getSharedScopes } from "$lib/stores/shared-scopes.svelte";
  import { overflowTooltip } from "$lib/utils/overflow-tooltip";
  import { sharedWithMe, type SharedWithMeRow } from "./shared-scopes-model";

  let {
    kinds,
    canOpen,
    onOpen,
  }: {
    /** The kinds this sidebar lists. */
    kinds: readonly SharedScopeKind[];
    /** Whether this surface can show the root now, so a row never leads to something it cannot open. */
    canOpen: (row: OpenableRow) => boolean;
    /** Opens a joined row that `canOpen` accepted. */
    onOpen: (row: OpenableRow) => void;
  } = $props();

  type OpenableRow = SharedWithMeRow & { rootKey: string };

  const KIND_ICONS = {
    project: FolderKanban,
    notes_folder: Folder,
    notes_page: FileText,
    chat_channel: Hash,
    chat_conversation: MessagesSquare,
  } as const satisfies Record<SharedScopeKind, unknown>;

  const { t } = getLocalization();
  const shared = getSharedScopes();
  const invitations = getInvitations();

  // The main window starts the invitations read; a sidebar starts the shared list, which the phone shell needs.
  onMount(() => shared.start());

  const rows = $derived(sharedWithMe(shared.roots, invitations.data?.invitations ?? [], kinds));
  const failed = $derived(shared.state.phase === "failed");

  function rowTitle(row: SharedWithMeRow): string {
    return row.title ?? t(`collaboration.indicators.untitled.${row.kind}`);
  }

  function rowDetail(row: SharedWithMeRow): string | null {
    if (row.status === "joining") return t("collaboration.indicators.joining");
    if (row.status === "ended") return t("collaboration.indicators.ended");
    return row.contextTitle === null ? null : t("collaboration.indicators.inContext", row.contextTitle);
  }

  /** Only a joined root this surface can show opens; joining and ended rows stay informational. */
  function openable(row: SharedWithMeRow): OpenableRow | null {
    if (row.status !== "joined" || row.rootKey === null) return null;
    const candidate = { ...row, rootKey: row.rootKey };
    return canOpen(candidate) ? candidate : null;
  }
</script>

{#if rows.length > 0 || failed}
  <section class="flex flex-col" aria-label={t("collaboration.indicators.sharedWithMe")} data-shared-with-me>
    <h3 class="explorer-section-title flex items-center px-2 text-muted-foreground">{t("collaboration.indicators.sharedWithMe")}</h3>
    {#if failed}
      <Notice class="mx-1" message={t("collaboration.indicators.loadFailed")} onRetry={shared.retry} retryLabel={t("collaboration.share.retry")} copy={false} />
    {/if}
    {#each rows as row (row.key)}
      {@const Icon = KIND_ICONS[row.kind]}
      {@const title = rowTitle(row)}
      {@const detail = rowDetail(row)}
      {@const target = openable(row)}
      <div class="explorer-row flex min-w-0 items-center" data-shared-row={row.status}>
        <button
          type="button"
          class="explorer-row-label flex min-w-0 flex-1 items-center gap-1.5 self-stretch px-2 text-left text-inherit disabled:cursor-default"
          disabled={target === null}
          onclick={() => { if (target) onOpen(target); }}
        >
          <Icon class="explorer-row-icon" aria-hidden="true" />
          <span class="min-w-0 flex-1 truncate" dir="auto" use:overflowTooltip={title}>{title}</span>
          {#if detail !== null}
            <span class="max-w-[50%] shrink-0 truncate text-muted-foreground" dir="auto">{detail}</span>
          {/if}
        </button>
      </div>
    {/each}
  </section>
{/if}
