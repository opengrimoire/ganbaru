<script lang="ts">
  import {
    NotesConflictError,
    type NotesConflictChoice,
    type NotesConflictErrorCode,
    type NotesConflictVersion,
    type NotesFieldConflict,
  } from "$lib/api/notes/conflicts";
  import { notesPersonName } from "$lib/notes/people";
  import SyncConflictCard from "$lib/components/sync/SyncConflictCard.svelte";
  import SyncConflictChoice from "$lib/components/sync/SyncConflictChoice.svelte";
  import NotesConflictBlockText from "./NotesConflictBlockText.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { NotesBlockTextChoice, NotesSettledBlockConflict } from "$lib/notes/conflicts/block-text-choices";
  import {
    NOTES_CONFLICT_ERROR_MESSAGE_KEYS,
    notesConflictErrorCanRetry,
    notesFieldConflictTitleKey,
    notesPropertyNameById,
    notesThreadStatusIsResolved,
    orderNotesFieldConflicts,
    previewNotesConflictText,
  } from "$lib/notes/conflicts/presentation";
  import { notesConflicts } from "$lib/stores/notes-conflicts.svelte";
  import { formatSyncTime, syncDeviceName } from "$lib/sync/status";

  /**
   * Surfaced conflicts of a page, read through the Notes conflicts store, and the block text conflicts this window
   * settled, which offer Undo until hidden.
   */
  let {
    pageId,
    properties,
    blockOrder,
    heldBlockIds = [],
    onResolved,
  }: {
    pageId: string;
    /** The page's composed properties, used to name a property whose value is in conflict. */
    properties: Readonly<Record<string, unknown>>;
    /** Block ids in page order, so block conflicts follow the page. */
    blockOrder: readonly string[];
    /** Blocks with a held local edit, whose own card asks first. */
    heldBlockIds?: readonly string[];
    /** Runs after a resolution so the open page shows the kept version. */
    onResolved: () => Promise<void> | void;
  } = $props();

  /** One card's action: running, or failed with the code that decides whether a retry is offered. */
  type CardAction =
    | { phase: "idle" }
    | { phase: "pending"; key: string; choice: string }
    | { phase: "failed"; key: string; code: NotesConflictErrorCode; retry: () => Promise<void> };

  const localization = getLocalization();
  const { t } = localization;
  const held = $derived(new Set(heldBlockIds));
  const conflicts = $derived(orderNotesFieldConflicts(
    (notesConflicts.read(pageId)?.conflicts ?? []).filter((conflict) => conflict.target !== "block_text" || !held.has(conflict.id)),
    blockOrder,
  ));
  const openBlockIds = $derived(new Set(conflicts.filter((conflict) => conflict.target === "block_text").map((conflict) => conflict.id)));
  const settled = $derived(notesConflicts.settled(pageId).filter((entry) => !openBlockIds.has(entry.conflict.id) && !held.has(entry.conflict.id)));
  let action = $state<CardAction>({ phase: "idle" });

  function conflictKey(conflict: NotesFieldConflict): string {
    return `${conflict.target}:${conflict.id}`;
  }

  function title(conflict: NotesFieldConflict): string {
    const key = notesFieldConflictTitleKey(conflict.target);
    if (key) return t(key);
    return t("notes.conflict.valueTitle", notesPropertyNameById(properties, conflict.id) ?? t("notes.conflict.unnamedProperty"));
  }

  function versionText(conflict: NotesFieldConflict, version: NotesConflictVersion): string {
    if (conflict.target !== "thread_status") return version.text;
    return notesThreadStatusIsResolved(version.text) ? t("notes.conflict.threadResolved") : t("notes.conflict.threadOpen");
  }

  function source(version: NotesConflictVersion): string {
    return t(
      "notes.conflict.versionBy",
      notesPersonName(version.person, t("notes.conflict.you"), t("notes.conflict.unknownPerson")),
      syncDeviceName(version.device, t("notes.conflict.thisDevice"), t("notes.conflict.otherDevice")),
      formatSyncTime(t, localization.locale, version.editedAtMs, Date.now()),
    );
  }

  function keptLabel(entry: Extract<NotesSettledBlockConflict, { phase: "kept" }>): string {
    if (entry.choice.kind === "version") return t("notes.conflict.keptVersion");
    return entry.conflict.versions.length > 2 ? t("notes.conflict.keptAll") : t("notes.conflict.keptBoth");
  }

  function keepAllLabel(conflict: NotesFieldConflict): string {
    return conflict.versions.length > 2 ? t("notes.conflict.keepAll") : t("notes.conflict.keepBoth");
  }

  function message(key: string): { text: string; kind: "resolved" | "error"; retry?: () => Promise<void> } {
    if (action.phase !== "failed" || action.key !== key) return { text: "", kind: "error" };
    const { code, retry } = action;
    return {
      text: t(NOTES_CONFLICT_ERROR_MESSAGE_KEYS[code]),
      kind: code === "resolved" ? "resolved" : "error",
      retry: notesConflictErrorCanRetry(code) ? retry : undefined,
    };
  }

  /** Runs one card action; a failure stays on that card with a retry when repeating it can help. */
  async function run(key: string, choice: string, work: () => Promise<void>): Promise<void> {
    if (action.phase === "pending") return;
    const attempt = async (): Promise<void> => {
      action = { phase: "pending", key, choice };
      try {
        await work();
        action = { phase: "idle" };
        await onResolved();
      } catch (cause: unknown) {
        const code = cause instanceof NotesConflictError ? cause.code : "failed";
        if (code === "failed") console.warn("Notes conflict choice could not be applied", cause);
        action = { phase: "failed", key, code, retry: attempt };
      }
    };
    await attempt();
  }

  function resolveField(conflict: NotesFieldConflict, version: NotesConflictVersion): void {
    const choice: NotesConflictChoice = version.displayed ? { kind: "displayed" } : { kind: "version", version: version.version };
    void run(conflictKey(conflict), version.version, () => notesConflicts.resolve(pageId, conflict, choice));
  }

  function chooseBlockText(conflict: NotesFieldConflict, choice: NotesBlockTextChoice): void {
    const label = choice.kind === "both" ? "both" : choice.version;
    void run(conflictKey(conflict), label, () => notesConflicts.chooseBlockText(pageId, conflict, choice));
  }

  function choose(conflict: NotesFieldConflict, version: NotesConflictVersion): void {
    if (conflict.target === "block_text") chooseBlockText(conflict, { kind: "version", version: version.version });
    else resolveField(conflict, version);
  }

  function undo(entry: NotesSettledBlockConflict): void {
    void run(conflictKey(entry.conflict), "undo", () => notesConflicts.undoBlockText(pageId, entry.conflict.id));
  }

  function hide(entry: NotesSettledBlockConflict): void {
    if (action.phase !== "idle" && action.key === conflictKey(entry.conflict)) action = { phase: "idle" };
    notesConflicts.dismissBlockText(pageId, entry.conflict.id);
  }

  function pending(key: string, choice: string): boolean {
    return action.phase === "pending" && action.key === key && action.choice === choice;
  }
</script>

{#snippet versionCard(conflict: NotesFieldConflict, reopened: NotesSettledBlockConflict | null)}
  {@const key = conflictKey(conflict)}
  {@const outcome = message(key)}
  <SyncConflictCard
    title={title(conflict)}
    hint={conflict.keepBoth ? t("notes.conflict.blockHint") : t("notes.conflict.hint")}
    message={outcome.text}
    messageKind={outcome.kind}
    onRetry={outcome.retry}
  >
    {#each conflict.versions as version (version.version)}
      <div class="flex min-w-0 flex-col gap-1 rounded-md bg-black/5 px-2 py-1.5 dark:bg-white/5">
        <div class="flex min-w-0 flex-wrap items-baseline gap-x-2 text-muted-foreground">
          <span class="min-w-0 wrap-anywhere">{source(version)}</span>
          {#if version.displayed}<span>{t("notes.conflict.shown")}</span>{/if}
        </div>
        {#if conflict.target === "block_text"}
          <NotesConflictBlockText view={version.blockText?.view ?? null} text={version.text} />
        {:else}
          {@const text = versionText(conflict, version)}
          <div class="max-h-32 overflow-y-auto whitespace-pre-wrap wrap-anywhere">
            {#if text.trim()}
              {previewNotesConflictText(text)}
            {:else}
              <span class="text-muted-foreground">{t("notes.conflict.empty")}</span>
            {/if}
          </div>
        {/if}
        <div class="flex flex-wrap items-center gap-1">
          <SyncConflictChoice
            disabled={action.phase === "pending"}
            pending={pending(key, version.version)}
            onclick={() => choose(conflict, version)}
          >{t("notes.conflict.keepVersion")}</SyncConflictChoice>
        </div>
      </div>
    {/each}
    {#if (conflict.keepBoth && conflict.versions.length > 1) || reopened}
      <div class="flex flex-wrap items-center gap-1">
        {#if conflict.keepBoth && conflict.versions.length > 1}
          <SyncConflictChoice
            disabled={action.phase === "pending"}
            pending={pending(key, "both")}
            onclick={() => chooseBlockText(conflict, { kind: "both" })}
          >{keepAllLabel(conflict)}</SyncConflictChoice>
        {/if}
        {#if reopened}
          <SyncConflictChoice disabled={action.phase === "pending"} onclick={() => hide(reopened)}>{t("notes.conflict.hide")}</SyncConflictChoice>
        {/if}
      </div>
    {/if}
  </SyncConflictCard>
{/snippet}

{#each conflicts as conflict (conflictKey(conflict))}
  {@render versionCard(conflict, null)}
{/each}
{#each settled as entry (entry.conflict.id)}
  {#if entry.phase === "reopened"}
    {@render versionCard(entry.conflict, entry)}
  {:else}
    {@const key = conflictKey(entry.conflict)}
    {@const outcome = message(key)}
    <SyncConflictCard title={keptLabel(entry)} message={outcome.text} messageKind={outcome.kind} onRetry={outcome.retry}>
      <div class="flex flex-wrap items-center gap-1">
        <SyncConflictChoice
          disabled={action.phase === "pending"}
          pending={pending(key, "undo")}
          onclick={() => undo(entry)}
        >{t("notes.conflict.undo")}</SyncConflictChoice>
        <SyncConflictChoice disabled={action.phase === "pending"} onclick={() => hide(entry)}>{t("notes.conflict.hide")}</SyncConflictChoice>
      </div>
    </SyncConflictCard>
  {/if}
{/each}
