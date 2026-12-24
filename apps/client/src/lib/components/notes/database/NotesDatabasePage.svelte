<script lang="ts">
  import { untrack } from "svelte";
  import FileText from "@lucide/svelte/icons/file-text";
  import Trash2 from "@lucide/svelte/icons/trash";
  import ShareEntry from "$lib/components/sharing/ShareEntry.svelte";
  import { notesPageTitle } from "$lib/notes/pages/title";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    beginLazyComponentLoad,
    rejectLazyComponentLoad,
    resolveLazyComponentLoad,
    type LazyComponentLoadState,
  } from "$lib/lazy-component-loader";
  import type { NotesEditorStore } from "$lib/stores/notes/editor-session.svelte";
  import { cn } from "$lib/utils";
  import { portal } from "$lib/utils/portal";
  import {
    loadNotesAdvancedBlock,
    readNotesAdvancedBlock,
    retryNotesAdvancedBlock,
    type LoadedNotesAdvancedBlock,
  } from "$lib/components/notes/editor-component-registry";
  import NotesLoadingSkeleton from "$lib/components/notes/NotesLoadingSkeleton.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { notesFailure, type NotesFailure } from "$lib/notes/failure";

  let {
    editorStore,
    mobileLayout = false,
    pageActionsTarget = null,
  }: {
    editorStore: NotesEditorStore;
    mobileLayout?: boolean;
    pageActionsTarget?: HTMLElement | null;
  } = $props();

  const { t } = getLocalization();
  const block = $derived(editorStore.selectedDatabaseBlock);
  const databaseTitle = $derived(block?.child_database.title || t("notes.untitled"));
  let actionError = $state<NotesFailure | null>(null);
  let deleting = $state(false);
  /** A database lives inside its note, so its Share entry shares that note. */
  const containingPage = $derived(editorStore.loadedPage);
  let rendererLoadState = $state<LazyComponentLoadState<
    "child-database",
    LoadedNotesAdvancedBlock
  > | null>(untrack(() => {
    const component = readNotesAdvancedBlock("child-database");
    return component ? { key: "child-database", status: "ready", requestId: 0, component } : null;
  }));

  /** Reuse the lazy block renderer and its bounded database session snapshots. A retry rejects when the load fails again. */
  function requestRenderer(retry = false): Promise<void> {
    if (!retry && rendererLoadState) return Promise.resolve();
    const loading = beginLazyComponentLoad(rendererLoadState, "child-database");
    rendererLoadState = loading;
    const request = retry ? retryNotesAdvancedBlock("child-database") : loadNotesAdvancedBlock("child-database");
    return request.then((component) => {
      if (!rendererLoadState) return;
      rendererLoadState = resolveLazyComponentLoad(rendererLoadState, "child-database", loading.requestId, component);
    }).catch((error: unknown) => {
      if (!rendererLoadState) return;
      rendererLoadState = rejectLazyComponentLoad(rendererLoadState, "child-database", loading.requestId, error);
      console.error("Load Notes database page failed", error);
      if (retry) throw error;
    });
  }

  /** Delete through the store's shared confirmation and mutation boundary. */
  async function deleteDatabase(blockId = block?.id): Promise<boolean> {
    if (!blockId || deleting) return false;
    deleting = true;
    actionError = null;
    try {
      return await editorStore.deleteBlock(blockId);
    } catch (error: unknown) {
      actionError = notesFailure(error, t("notes.databaseChangeFailed"));
      return false;
    } finally {
      deleting = false;
    }
  }

  /** Follow a linked database's canonical source through the owning workspace. */
  async function openDatabase(blockId: string): Promise<void> {
    actionError = null;
    try {
      await editorStore.openDatabase(blockId);
    } catch (error: unknown) {
      actionError = notesFailure(error, t("notes.databaseOpenFailed"));
    }
  }

  /** Open database rows using the normal Notes pane navigation. */
  function selectPage(pageId: string): void {
    void editorStore.openPageContextually(pageId).catch((error: unknown) => {
      actionError = notesFailure(error, t("notes.databaseRowOpenFailed"));
    });
  }

  /** Keep an acknowledged title save tied to its block after returning to the note. */
  function createTitleSavedHandler(blockId: string): (databaseId: string, title: string) => void {
    return (databaseId, title) => editorStore.reconcileDatabaseTitle(blockId, databaseId, title);
  }

  $effect(() => { if (block) untrack(() => void requestRenderer()); });
</script>

{#snippet actions()}
  <button
    type="button"
    class="flex items-center justify-center hover:bg-accent {mobileLayout ? 'mobile-chrome-button w-(--mobile-chrome-column)' : 'h-7 rounded-md px-2'}"
    aria-label={t("notes.databaseOpenContainingNote")}
    title={t("notes.databaseOpenContainingNote")}
    onclick={() => editorStore.closeDatabase()}
  >
    <FileText size={16} strokeWidth={1.75} />
  </button>
  {#if containingPage}
    <ShareEntry
      scope={{ kind: "notes_page", rootKey: containingPage.id }}
      title={notesPageTitle(containingPage, t("notes.untitled"))}
      {mobileLayout}
      buttonClass={(open) => cn("flex items-center justify-center hover:bg-accent", mobileLayout ? "mobile-chrome-button w-(--mobile-chrome-column)" : "h-7 rounded-md px-2", open && "bg-accent")}
    />
  {/if}
  <button
    type="button"
    class="flex items-center justify-center text-destructive hover:bg-accent {mobileLayout ? 'mobile-chrome-button w-(--mobile-chrome-column)' : 'h-7 rounded-md px-2'}"
    aria-label={t("notes.databaseDelete")}
    title={t("notes.databaseDelete")}
    disabled={deleting}
    onclick={() => { void deleteDatabase(); }}
  >
    <Trash2 size={16} strokeWidth={1.75} />
  </button>
{/snippet}

<section class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden" data-notes-database-page={editorStore.selectedDatabaseBlockId}>
  {#if pageActionsTarget}
    <div use:portal={pageActionsTarget} class="flex items-center gap-1">{@render actions()}</div>
  {:else}
    <div class="flex shrink-0 justify-end gap-1 px-3 py-2">{@render actions()}</div>
  {/if}
  <div class="min-h-0 min-w-0 flex-1 overflow-auto px-4 py-4 sm:px-6">
    {#if actionError}<Notice class="mb-3 text-sm" message={actionError.message} copy={actionError.detail} />{/if}
    {#if block}
      {#if rendererLoadState?.status === "ready" && rendererLoadState.component.kind === "child-database"}
        {@const DatabaseRenderer = rendererLoadState.component.component}
        <DatabaseRenderer
          {block}
          focusBlockId={null}
          focusRequestId={0}
          onFocusBlock={() => {}}
          onKeydown={() => {}}
          onSelectPage={selectPage}
          onOpenDatabase={openDatabase}
          onDeleteDatabase={deleteDatabase}
          onCreateLinkedDatabaseView={(id) => editorStore.createLinkedDatabaseViewAfter(id)}
          onTitleSaved={createTitleSavedHandler(block.id)}
        />
      {:else if rendererLoadState?.status === "failed"}
        <div class="h-full min-h-48 text-sm">
          <Notice layout="fill" message={t("common.viewLoadFailed", databaseTitle)} copy={false} onRetry={() => requestRenderer(true)} />
        </div>
      {:else}
        <NotesLoadingSkeleton kind="database" />
      {/if}
    {:else}
      <NotesLoadingSkeleton kind="database" />
    {/if}
  </div>
</section>
