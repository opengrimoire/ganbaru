<!--
  @component
  Edits the skipped parts of one track outside Review. The track plays here through the Review player, and the
  playback it interrupts comes back when the dialog closes.
-->
<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { onDestroy, onMount, untrack } from "svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { MusicBuilderInspectorController } from "$lib/music/builder/inspector.svelte";
  import { editMusicSkipParts, type MusicSkipPartsEditor as SkipPartsEditor } from "$lib/music/builder/skip-parts-editor.svelte";
  import type { LocalRootBinding, MusicInspectorDetail, MusicItemListEntry } from "$lib/music/library/contracts";
  import { musicReviewArtworkDataUrl, musicReviewDurationMs, musicReviewVideoPath } from "$lib/music/review";
  import type { MusicReviewAuditionController } from "$lib/music/review/audition.svelte";
  import { followMusicSkipParts } from "$lib/music/review/skip-parts-playback.svelte";
  import { musicErrorMessage } from "$lib/music/user-errors";
  import MusicBuilderDialog from "./MusicBuilderDialog.svelte";
  import MusicReviewArtwork from "./MusicReviewArtwork.svelte";
  import MusicSkipPartsEditor from "./MusicSkipPartsEditor.svelte";

  type Phase =
    | { kind: "loading" }
    | { kind: "failed"; message: string }
    | { kind: "editing"; detail: MusicInspectorDetail; editor: SkipPartsEditor };

  let {
    item,
    startMs,
    bindings,
    inspector,
    audition,
    onClose,
  }: {
    item: MusicItemListEntry;
    /** Where the track was playing when the dialog opened, or 0 when it was not. */
    startMs: number;
    bindings: readonly LocalRootBinding[];
    inspector: MusicBuilderInspectorController;
    audition: MusicReviewAuditionController;
    /** Closes the dialog, reporting whether the parts changed. */
    onClose: (changed: boolean) => void;
  } = $props();

  const { t } = getLocalization();
  let phase = $state.raw<Phase>({ kind: "loading" });
  let artworkUrl = $state<string | null>(null);
  let starting = $state(false);
  let destroyed = false;

  const player = $derived(audition.musicPlayer);
  const editor = $derived(phase.kind === "editing" ? phase.editor : null);
  const ready = $derived(audition.ownsPlayback && audition.reviewItemId === item.id);
  const durationMs = $derived(musicReviewDurationMs(ready ? player.snapshot.durationMs : null, item.durationMs));
  const playbackError = $derived(audition.errorFor(item.id));

  followMusicSkipParts(() => player, () => ({
    active: ready && editor !== null && editor.markedMs === null,
    parts: editor?.parts ?? [],
    editing: true,
  }));

  onMount(() => { void open(); });
  onDestroy(() => {
    destroyed = true;
    void untrack(() => editor)?.saveDetached((message) => { audition.musicPlayer.playerError = message; });
    void audition.restore();
  });

  async function open(): Promise<boolean> {
    phase = { kind: "loading" };
    let detail: MusicInspectorDetail;
    try {
      inspector.invalidate(item.id);
      detail = await inspector.load(item.id);
    } catch (cause) {
      if (!destroyed) phase = { kind: "failed", message: musicErrorMessage(cause, t("music.errors.libraryLoadFailed")) };
      return false;
    }
    if (destroyed) return false;
    phase = { kind: "editing", detail, editor: editMusicSkipParts(detail, inspector) };
    void musicReviewArtworkDataUrl(detail, bindings).then((url) => { artworkUrl = url; }, () => { artworkUrl = null; });
    void start(detail).then((playing) => playing && startMs > 0 ? player.seekToMs(startMs) : undefined);
    return true;
  }

  async function start(detail: MusicInspectorDetail): Promise<boolean> {
    starting = true;
    try {
      const playing = await audition.preview(detail, bindings, true);
      if (destroyed) await audition.restore();
      return playing && !destroyed;
    } finally {
      starting = false;
    }
  }

  function togglePlay(): void {
    if (phase.kind !== "editing" || starting) return;
    if (ready) void player.togglePlay();
    else void start(phase.detail);
  }

  async function close(): Promise<void> {
    if (!editor) onClose(false);
    else if (await editor.finish()) onClose(editor.changed);
  }
</script>

<MusicBuilderDialog
  title={t("music.skipParts.title")}
  titleId="music-skip-parts-title"
  description={item.artist ? `${item.title} · ${item.artist}` : item.title}
  onDismiss={() => { void close(); }}
  onClose={() => { void close(); }}
>
  {#snippet leading()}
    <MusicReviewArtwork {item} {player} {ready} {artworkUrl} videoPath={phase.kind === "editing" ? musicReviewVideoPath(phase.detail, bindings) : null} surfaceOwner="playlist-builder-skip-parts" surfacePriority={110} dialog />
  {/snippet}
  <div class="pt-1">
    {#if phase.kind === "loading"}
      <div class="grid h-28 place-items-center text-muted-foreground" role="status" aria-label={t("music.builder.loading")}><LoaderCircle size={20} strokeWidth={3} class="animate-spin motion-reduce:animate-none" /></div>
    {:else if phase.kind === "failed"}
      <Notice class="text-xs" message={phase.message} onRetry={open} />
    {:else}
      <MusicSkipPartsEditor editor={phase.editor} {player} {ready} starting={starting || (ready && player.tabLoading)} {durationMs} onTogglePlay={togglePlay} />
      {#if playbackError}<Notice class="mt-2 text-xs" message={playbackError} onRetry={() => phase.kind === "editing" && start(phase.detail)} />{/if}
    {/if}
  </div>
</MusicBuilderDialog>
