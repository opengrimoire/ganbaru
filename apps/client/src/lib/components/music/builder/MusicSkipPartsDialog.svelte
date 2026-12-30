<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import Timer from "@lucide/svelte/icons/timer";
  import Trash2 from "@lucide/svelte/icons/trash";
  import { onDestroy, onMount, tick } from "svelte";
  import { getMusicInspectorDetail, saveMusicAdvancedMembership } from "$lib/api/music-library";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatMusicDuration } from "$lib/music/builder/presentation";
  import {
    MUSIC_SKIP_PART_LIMIT,
    musicSkipPartDraft,
    musicSkipPartsWrites,
    normalizeMusicSkipTime,
    readMusicSkipParts,
    selectMusicSkipParts,
    type MusicSkipPartDraft,
    type MusicSkipPartsIssue,
  } from "$lib/music/builder/skip-parts";
  import type { MusicItemListEntry } from "$lib/music/library/contracts";
  import { musicErrorMessage } from "$lib/music/user-errors";
  import MusicBuilderDialog from "./MusicBuilderDialog.svelte";

  type Row = MusicSkipPartDraft & { id: number };
  type Phase =
    | { kind: "loading" }
    | { kind: "load-failed"; message: string }
    | { kind: "editing"; error: string | null }
    | { kind: "saving" };

  let {
    item,
    playlistId,
    positionMs,
    onSaved,
    onClose,
  }: {
    item: MusicItemListEntry;
    playlistId: string;
    /** Playback position of this track, or null while the player holds another one. */
    positionMs: number | null;
    onSaved: () => Promise<void>;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  let body = $state<HTMLElement | null>(null);
  let phase = $state<Phase>({ kind: "loading" });
  let rows = $state<Row[]>([]);
  let shared = $state(false);
  let everyPlaylist = $state(false);
  let issue = $state<{ kind: MusicSkipPartsIssue; rowId: number | null } | null>(null);
  let nextRowId = 0;
  let destroyed = false;
  const saving = $derived(phase.kind === "saving");

  onMount(() => { void load(); });
  onDestroy(() => { destroyed = true; });

  function row(draft: MusicSkipPartDraft): Row {
    nextRowId += 1;
    return { ...draft, id: nextRowId };
  }

  async function load(): Promise<void> {
    phase = { kind: "loading" };
    try {
      const selection = selectMusicSkipParts(await getMusicInspectorDetail(item.id), playlistId);
      if (destroyed) return;
      if (!selection) { onClose(); return; }
      rows = (selection.parts.length > 0 ? selection.parts : [null]).map((part) => row(musicSkipPartDraft(part)));
      shared = selection.shared;
      everyPlaylist = selection.shared && selection.uniform;
      phase = { kind: "editing", error: null };
      await focusRow(rows[0].id);
    } catch (cause) {
      if (!destroyed) phase = { kind: "load-failed", message: musicErrorMessage(cause, t("music.errors.trackSettingsLoadFailed")) };
    }
  }

  async function focusRow(rowId: number): Promise<void> {
    await tick();
    body?.querySelector<HTMLInputElement>(`[data-skip-part="${rowId}"] input`)?.focus();
  }

  function addPart(): void {
    const added = row(musicSkipPartDraft(null));
    rows.push(added);
    void focusRow(added.id);
  }

  function removePart(rowId: number): void {
    rows = rows.filter((entry) => entry.id !== rowId);
    issue = null;
  }

  function useCurrentTime(entry: Row, field: "start" | "end"): void {
    if (positionMs === null) return;
    entry[field] = formatMusicDuration(Math.floor(positionMs / 1_000) * 1_000);
    issue = null;
  }

  async function save(): Promise<void> {
    if (phase.kind !== "editing") return;
    const result = readMusicSkipParts(rows, item.durationMs);
    if (result.kind === "invalid") {
      issue = { kind: result.issue, rowId: result.index === null ? null : rows[result.index].id };
      return;
    }
    issue = null;
    phase = { kind: "saving" };
    try {
      // Read again so a retry after a partial save uses the current version of every playlist.
      const detail = await getMusicInspectorDetail(item.id);
      for (const write of musicSkipPartsWrites(detail, playlistId, result.parts, everyPlaylist, Date.now())) {
        await saveMusicAdvancedMembership(write);
      }
      await onSaved();
      if (!destroyed) onClose();
    } catch (cause) {
      if (!destroyed) phase = { kind: "editing", error: musicErrorMessage(cause, t("music.errors.trackSettingsSaveFailed")) };
    }
  }

  function saveOnEnter(event: KeyboardEvent): void {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    void save();
  }
</script>

<MusicBuilderDialog
  title={t("music.skipParts.title")}
  titleId="music-skip-parts-title"
  description={item.title}
  size="small"
  dismissDisabled={saving}
  onDismiss={onClose}
>
  <div bind:this={body}>
    {#if phase.kind === "loading"}
      <div class="h-(--control-height) animate-pulse rounded-lg bg-secondary motion-reduce:animate-none" role="status" aria-label={t("music.builder.loading")}></div>
    {:else if phase.kind === "load-failed"}
      <Notice class="text-xs" message={phase.message} onRetry={() => { void load(); }} />
    {:else}
      <ul class="grid gap-2">
        {#each rows as entry, index (entry.id)}
          <li class="flex items-center gap-2" data-skip-part={entry.id}>
            {@render timeField(entry, "start", index)}
            <span class="shrink-0 text-xs text-muted-foreground">{t("music.skipParts.to")}</span>
            {@render timeField(entry, "end", index)}
            <button type="button" class="grid size-(--control-height) shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50" disabled={saving} aria-label={t("music.skipParts.remove", index + 1)} onclick={() => removePart(entry.id)}><Trash2 size={14} /></button>
          </li>
        {/each}
      </ul>
      {#if issue}<p class="mt-2 text-xs text-destructive" role="alert">{t(`music.skipParts.issue.${issue.kind}`)}</p>{/if}
      <button type="button" class="mt-2 inline-flex min-h-(--control-height) items-center gap-1.5 rounded-md px-2 text-xs font-medium text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50" disabled={saving || rows.length >= MUSIC_SKIP_PART_LIMIT} onclick={addPart}><Plus size={14} />{t("music.skipParts.add")}</button>
      {#if shared}
        <label class="mt-3 flex items-center gap-2 text-xs"><Checkbox bind:checked={everyPlaylist} disabled={saving} />{t("music.skipParts.everyPlaylist")}</label>
      {/if}
      {#if phase.kind === "editing" && phase.error}<Notice class="mt-3 text-xs" message={phase.error} />{/if}
    {/if}
  </div>

  {#snippet footer()}
    <button type="button" onclick={onClose} disabled={saving} class="min-h-10 rounded-md border border-border bg-card px-3.5 py-2 text-sm font-medium hover:bg-accent disabled:opacity-50">{t("music.builder.cancel")}</button>
    <button type="button" onclick={() => { void save(); }} disabled={phase.kind !== "editing"} class="min-h-10 rounded-md border border-border bg-primary px-3.5 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-50">{t("common.save")}</button>
  {/snippet}
</MusicBuilderDialog>

{#snippet timeField(entry: Row, field: "start" | "end", index: number)}
  <div class="field flex min-w-0 flex-1 items-center gap-1 px-2.5 text-sm">
    <input
      class="field-bare w-0 tabular-nums"
      inputmode="numeric"
      autocomplete="off"
      placeholder={field === "start" ? t("music.skipParts.trackStart") : t("music.skipParts.trackEnd")}
      aria-label={field === "start" ? t("music.skipParts.startOf", index + 1) : t("music.skipParts.endOf", index + 1)}
      aria-invalid={issue?.rowId === entry.id}
      disabled={saving}
      bind:value={entry[field]}
      oninput={() => { issue = null; }}
      onblur={() => { entry[field] = normalizeMusicSkipTime(entry[field]); }}
      onkeydown={saveOnEnter}
    />
    {#if positionMs !== null}
      <button type="button" class="-mr-1 grid size-6 shrink-0 place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground pointer-coarse:size-8" disabled={saving} title={t("music.skipParts.useCurrentTime")} aria-label={t("music.skipParts.useCurrentTime")} onclick={() => useCurrentTime(entry, field)}><Timer size={14} /></button>
    {/if}
  </div>
{/snippet}
