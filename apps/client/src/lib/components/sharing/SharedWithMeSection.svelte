<!--
  @component
  The "Shared with me" section of a sidebar: items others share with the person that this sidebar holds, then
  invitations still joining. Rows this sidebar opens are buttons; the rest are plain text with a short note. It renders
  nothing while there is nothing to list, and a failed read shows its error with a retry in its place.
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
  import { sharedWithMe, sharedWithMeEntries, type HeldSharedWithMeRow, type SharedWithMeEntry, type SharedWithMeRow } from "./shared-scopes-model";

  let {
    kinds,
    listsHeldWithoutParent = true,
    isHere,
    onOpen,
  }: {
    /** The kinds this sidebar lists. */
    kinds: readonly SharedScopeKind[];
    /** Whether this sidebar lists roots held without their parent; false where another sidebar of the same kinds lists them. */
    listsHeldWithoutParent?: boolean;
    /** Whether this sidebar lists the root now, such as a page of the open project; other roots are left to their own sidebar. */
    isHere: (row: HeldSharedWithMeRow) => boolean;
    /** Opens a joined row that `isHere` accepted. */
    onOpen: (row: HeldSharedWithMeRow) => void;
  } = $props();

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

  const entries = $derived(sharedWithMeEntries(sharedWithMe(shared.roots, invitations.data?.invitations ?? [], kinds), isHere, listsHeldWithoutParent));
  const failed = $derived(shared.state.phase === "failed" || (shared.state.phase === "ready" && shared.state.refreshError !== null));

  function rowTitle(row: SharedWithMeRow): string {
    return row.title ?? t(`collaboration.indicators.untitled.${row.kind}`);
  }

  function entryDetail(entry: SharedWithMeEntry): string | null {
    if (entry.action === "inform") return t(`collaboration.indicators.note.${entry.note}`);
    return entry.row.contextTitle === null ? null : t("collaboration.indicators.inContext", entry.row.contextTitle);
  }
</script>

{#if entries.length > 0 || failed}
  <section class="flex flex-col" aria-label={t("collaboration.indicators.sharedWithMe")} data-shared-with-me>
    <h3 class="explorer-section-title flex items-center px-2 text-muted-foreground">{t("collaboration.indicators.sharedWithMe")}</h3>
    {#if failed}
      <Notice class="mx-1" message={t("collaboration.indicators.loadFailed")} onRetry={shared.retry} retryLabel={t("collaboration.share.retry")} copy={false} />
    {/if}
    {#each entries as entry (entry.row.key)}
      {@const Icon = KIND_ICONS[entry.row.kind]}
      {@const title = rowTitle(entry.row)}
      {@const detail = entryDetail(entry)}
      {#if entry.action === "open"}
        {@const target = entry.row}
        <div class="explorer-row flex min-w-0 items-center" data-shared-row={entry.row.status}>
          <button
            type="button"
            class="explorer-row-label flex min-w-0 flex-1 items-center gap-1.5 self-stretch px-2 text-left text-inherit"
            onclick={() => onOpen(target)}
          >
            <Icon class="explorer-row-icon" aria-hidden="true" />
            <span class="min-w-0 flex-1 truncate" dir="auto" use:overflowTooltip={title}>{title}</span>
            {#if detail !== null}
              <span class="max-w-[50%] shrink-0 truncate text-muted-foreground" dir="auto">{detail}</span>
            {/if}
          </button>
        </div>
      {:else}
        <div class="explorer-row-label flex min-h-(--explorer-row-height) min-w-0 items-center gap-1.5 px-2 text-muted-foreground" data-shared-row={entry.row.status} data-shared-note={entry.note}>
          <Icon class="explorer-row-icon opacity-70" aria-hidden="true" />
          <span class="min-w-0 flex-1 truncate" dir="auto" use:overflowTooltip={title}>{title}</span>
          <span class="max-w-[50%] shrink-0 truncate" dir="auto">{detail}</span>
        </div>
      {/if}
    {/each}
  </section>
{/if}
