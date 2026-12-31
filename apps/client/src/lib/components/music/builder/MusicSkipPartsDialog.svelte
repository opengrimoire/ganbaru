<!--
  @component
  Chooses the parts of one track that play. The track plays here through the Review player. Review goes on with it when
  the dialog closes, and anywhere else the playback that it interrupted comes back.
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
    inReview,
    onClose,
  }: {
    item: MusicItemListEntry;
    /** Where the track was playing when the dialog opened, or 0 when it was not. */
    startMs: number;
    bindings: readonly LocalRootBinding[];
    inspector: MusicBuilderInspectorController;
    audition: MusicReviewAuditionController;
    /** Whether Review opened the dialog, so Review owns the player before and after it. */
    inReview: boolean;
    /** Closes the dialog, reporting whether the parts changed. */
    onClose: (changed: boolean) => void;
  } = $props();

  const { t } = getLocalization();
  let phase = $state.raw<Phase>({ kind: "loading" });
  let artworkUrl = $state<string | null>(null);
  let starting = $state(false);
  let destroyed = false;
  /** Read once, because the page clears what the dialog is for while it closes. */
  const reviewKeepsPlayer = untrack(() => inReview);

  const player = $derived(audition.musicPlayer);
  const editor = $derived(phase.kind === "editing" ? phase.editor : null);
  const ready = $derived(audition.ownsPlayback && audition.reviewItemId === item.id);
  const durationMs = $derived(musicReviewDurationMs(ready ? player.snapshot.durationMs : null, item.durationMs));
  const playbackError = $derived(audition.errorFor(item.id));

  const seeker = followMusicSkipParts(() => player, () => ({ active: ready && editor !== null, parts: editor?.parts ?? [] }));

  onMount(() => { void open(); });
  onDestroy(() => {
    destroyed = true;
    void untrack(() => editor)?.saveDetached((message) => { audition.musicPlayer.playerError = message; });
    if (!reviewKeepsPlayer) void audition.restore();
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
    const alreadyHeld = ready;
    void start(detail).then((playing) => { if (playing && !alreadyHeld && startMs > 0) seeker.seekTo(startMs); });
    return true;
  }

  async function start(detail: MusicInspectorDetail): Promise<boolean> {
    starting = true;
    try {
      const playing = await audition.preview(detail, bindings, true);
      if (destroyed && !reviewKeepsPlayer) await audition.restore();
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
      <MusicSkipPartsEditor editor={phase.editor} {player} {seeker} {ready} starting={starting || (ready && player.tabLoading)} {durationMs} onTogglePlay={togglePlay} />
      {#if playbackError}<Notice class="mt-2 text-xs" message={playbackError} onRetry={() => phase.kind === "editing" && start(phase.detail)} />{/if}
    {/if}
  </div>
</MusicBuilderDialog>
