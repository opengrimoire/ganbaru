<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { onDestroy, untrack } from "svelte";
  import MusicTabAccessGuide, { readMusicTabAccess, startsWithMusicTabAccess } from "$lib/components/music/MusicTabAccessGuide.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import MusicOnlineLinkGuide from "$lib/components/music/builder/MusicOnlineLinkGuide.svelte";
  import type { MusicTabService } from "$lib/api/music";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { OnlineMusicSource } from "$lib/music/sources";
  import { musicErrorMessage } from "$lib/music/user-errors";
  import type { MusicAddSourceKind, MusicLocalSourceSelection } from "$lib/music/sources/drafts";
  import type { MusicSourcesController } from "$lib/music/sources/controller.svelte";
  import type { MusicOnlineSourcePreview } from "$lib/music/sources/online-resolution-state";
  import { leftMusicTabInFront } from "$lib/music/sources/refresh";
  import { focusMusicWindow } from "$lib/music/session/platform-controls";
  import MusicBuilderDialog from "./MusicBuilderDialog.svelte";
  import MusicOnlineSourcePreviewPanel from "./MusicOnlineSourcePreview.svelte";

  let {
    controller,
    kind,
    localSource = null,
    onClose,
    onSaved,
  }: {
    controller: MusicSourcesController;
    kind: MusicAddSourceKind;
    localSource?: MusicLocalSourceSelection | null;
    onClose: () => void;
    onSaved: () => void;
  } = $props();

  const { t } = getLocalization();
  const online = $derived(kind === "online");
  let localSelection = $state(untrack(() => localSource?.selection ?? null));
  let localRelationship = $state<MusicLocalSourceSelection["relationship"]>(untrack(() => localSource?.relationship ?? "separate"));
  let name = $state(untrack(() => localSource?.name ?? ""));
  let link = $state("");
  let preview = $state<MusicOnlineSourcePreview | null>(null);
  let error = $state<string | null>(null);
  let saving = $state(false);
  let resolveRequest = 0;
  /** What the typed link leads to, or null while it is not a link that the library takes. */
  let linkSource = $state.raw<OnlineMusicSource | null>(null);
  let linkRequest = 0;
  const linkService = $derived.by((): MusicTabService | null => {
    if (!linkSource) return null;
    return linkSource.kind === "youtube-video" || linkSource.kind === "youtube-playlist" ? "youtube" : "spotify";
  });
  /**
   * The service to turn on before the link can be read: the one of the link, or, before there is a link, YouTube while the
   * browser may play neither. It follows the shared status, so the guide leaves as soon as the switch is on.
   */
  const accessService = $derived.by((): MusicTabService | null => {
    if (!online || preview) return null;
    if (linkService) return startsWithMusicTabAccess(linkService) ? linkService : null;
    return startsWithMusicTabAccess("youtube") && startsWithMusicTabAccess("spotify") ? "youtube" : null;
  });
  /** A YouTube video is the only link that is read without the browser. */
  const waitsForAccess = $derived(accessService !== null && linkSource !== null && linkSource.kind !== "youtube-video");
  /** A short link counts as a playlist once a read reports how far it is, which a single song never does. */
  const readsPlaylist = $derived(
    linkSource?.kind === "youtube-playlist"
      || linkSource?.kind === "spotify-playlist"
      || (linkSource?.kind === "spotify-short-link" && controller.resolutionProgress !== null),
  );
  const isPlaylist = $derived(preview?.kind === "youtube-playlist" || preview?.kind === "spotify-playlist");
  /** The guide shows an error in the place of its text, so its scene does not move. */
  const showsLinkGuide = $derived(online && !accessService && !isPlaylist);

  async function chooseLocal(): Promise<void> {
    error = null;
    const result = await controller.chooseLocalFolder();
    if (!result) return;
    localSelection = result.selection;
    localRelationship = result.relationship;
    name = result.name;
  }

  /** Resolve the typed link into a preview, ignoring a result that lands after the link changed. */
  async function resolveLink(): Promise<void> {
    const request = ++resolveRequest;
    error = null;
    const parsed = await controller.parseOnlineInput(link);
    if (request !== resolveRequest) return;
    if (!parsed.source) {
      error = parsed.error;
      return;
    }
    preview = null;
    const resolved = await controller.resolveOnline(parsed.source);
    if (request !== resolveRequest) return;
    preview = resolved;
    // The browser came to the front to read a Spotify playlist, unless the person left it for something else.
    const browserInFront = resolved
      ? resolved.kind === "spotify-playlist" && resolved.readEnd !== "hidden"
      : (parsed.source.kind === "spotify-playlist" || parsed.source.kind === "spotify-short-link")
        && leftMusicTabInFront(controller.resolutionProgress);
    if (browserInFront) focusMusicWindow();
    if (resolved) {
      if (!name.trim()) name = resolved.title;
      return;
    }
    const failure = controller.resolutionError;
    if (controller.resolutionNeedsAccess) {
      // The switch may have been turned off since the last look, and then the guide explains more than the error.
      await readMusicTabAccess();
      if (request !== resolveRequest || accessService) return;
    }
    error = failure;
  }

  /** Close the dialog, which also stops a read that is still running in the browser. */
  function cancel(): void {
    stopResolving();
    onClose();
  }

  function stopResolving(): void {
    resolveRequest += 1;
    controller.cancelResolution();
  }

  /** Read the link as it is typed, for the guidance of its service. The last link stays until the new one is read. */
  async function readTypedLink(value: string): Promise<void> {
    const request = ++linkRequest;
    if (!value.trim()) {
      linkSource = null;
      return;
    }
    const { source } = await controller.parseOnlineInput(value);
    if (request === linkRequest) linkSource = source;
  }

  /** Drop the preview and any resolution still running for the previous link. */
  function editLink(value: string): void {
    stopResolving();
    void readTypedLink(value);
    if (preview) name = "";
    preview = null;
    error = null;
  }

  onDestroy(stopResolving);

  async function saveLocal(): Promise<void> {
    if (!localSelection || localRelationship === "duplicate") return;
    saving = true;
    error = null;
    try {
      await controller.addLocalFolder(localSelection, name);
      onSaved();
    } catch (cause) {
      error = musicErrorMessage(cause, t("music.errors.folderAddFailed"));
    } finally {
      saving = false;
    }
  }

  async function saveOnline(): Promise<void> {
    if (!preview) return;
    saving = true;
    error = null;
    try {
      await controller.addOnline(preview, name);
      onSaved();
    } catch (cause) {
      error = musicErrorMessage(cause, t("music.errors.sourceAddFailed"));
    } finally {
      saving = false;
    }
  }
</script>

<MusicBuilderDialog
  title={t(online ? "music.builder.addLink" : "music.builder.localFolder")}
  titleId="music-add-source-title"
  size={online ? "large" : "small"}
  steady={online}
  dismissDisabled={controller.busy || controller.resolving || saving}
  onDismiss={onClose}
  onClose={cancel}
  closeDisabled={controller.busy || saving}
  footer={!online || preview ? actions : undefined}
>
  <div class={["source-dialog-scroll", online && "flex h-full flex-col gap-4"]} data-add-source-kind={kind}>
    {#if !online}
      {#if localSelection}
        <div class="rounded-md bg-secondary/55 p-3">
          <p class="truncate text-sm font-medium" title={localSelection.folderPath}>{localSelection.displayName ?? localSelection.folderPath.split(/[\\/]/).filter(Boolean).at(-1)}</p>
          <p class="mt-1 text-xs text-muted-foreground">{t("music.builder.previewFound", localSelection.tracks.length)}</p>
          {#if localSelection.truncated}<p class="mt-2 text-xs leading-relaxed text-muted-foreground">{t("music.builder.previewTruncated")}</p>{/if}
        </div>
        {#if localRelationship === "duplicate"}<p class="mt-3 text-xs text-destructive">{t("music.builder.duplicateFolder")}</p>{:else if localRelationship !== "separate"}<p class="mt-3 text-xs text-destructive">{t("music.builder.nestedFolder")}</p>{/if}
        <button type="button" class="mt-3 text-xs font-medium text-primary hover:underline" onclick={() => { void chooseLocal(); }}>{t("music.builder.chooseDifferentFolder")}</button>
      {/if}
      {#if error}<Notice class="mt-3 text-sm" message={error} />{/if}
    {:else}
      <label class="block shrink-0">
        <span class="sr-only">{t("music.builder.onlineLink")}</span>
        <span class="grid grid-cols-[minmax(0,1fr)_auto] gap-2 max-[480px]:grid-cols-1">
          <input data-dialog-autofocus bind:value={link} oninput={(event) => { editLink(event.currentTarget.value); }} class="source-input field min-w-0" placeholder={t("music.builder.onlineLink")} />
          <button type="button" onclick={() => { void resolveLink(); }} disabled={controller.resolving || !link.trim() || waitsForAccess} class="source-action h-(--control-height)">{#if controller.resolving}<LoaderCircle class="animate-spin motion-reduce:animate-none" size={15} />{:else}{t("music.builder.resolveLink")}{/if}</button>
        </span>
      </label>
      {#if preview}
        <MusicOnlineSourcePreviewPanel {preview} onReadAgain={() => { void resolveLink(); }} />
        {#if isPlaylist}<label class="block shrink-0"><span class="mb-1.5 block text-xs font-medium">{t("music.builder.sourceName")}</span><input bind:value={name} class="source-input field" maxlength="200" /></label>{/if}
        {#if isPlaylist && preview.duplicateCount > 0}<p class="shrink-0 text-xs text-muted-foreground">{t("music.builder.knownDuplicates", preview.duplicateCount)}</p>{/if}
      {/if}
      {#if showsLinkGuide}
        <MusicOnlineLinkGuide
          topic={linkService === "spotify" && !preview ? "playlist-read" : "playback"}
          service={linkService ?? "youtube"}
          reading={controller.resolving && readsPlaylist}
          progress={controller.resolutionProgress}
          {error}
        />
      {:else if error}
        <Notice class="shrink-0 text-sm" message={error} />
      {/if}
      {#if accessService}<MusicTabAccessGuide service={accessService} fill />{/if}
    {/if}
  </div>
</MusicBuilderDialog>

{#snippet actions()}
  {#if !online}
    <button type="button" onclick={() => { void saveLocal(); }} disabled={!localSelection || !name.trim() || localRelationship === "duplicate" || saving} class="source-save">{t("music.builder.saveAndScan")}</button>
  {:else}
    <button type="button" onclick={() => { void saveOnline(); }} disabled={saving} class="source-save">{t("music.builder.addToLibrary")}</button>
  {/if}
{/snippet}

<style>
  .source-dialog-scroll { scrollbar-width: thin; scrollbar-color: color-mix(in srgb, var(--foreground) 18%, transparent) transparent; }
  .source-action { border-radius: var(--floating-item-radius); }
  .source-input { width: 100%; padding-inline: 0.75rem; color: var(--foreground); font-size: calc(0.875rem * var(--type-scale)); }
  .source-action, .source-save { display: inline-flex; align-items: center; justify-content: center; gap: 0.35rem; border: 1px solid var(--border); padding-inline: 0.95rem; font-size: calc(0.875rem * var(--type-scale)); font-weight: 500; white-space: nowrap; }
  .source-action { background: var(--primary); color: var(--primary-foreground); }
  .source-save { min-height: var(--control-height); border-radius: 0.375rem; background: var(--primary); color: var(--primary-foreground); }
  .source-action:disabled, .source-save:disabled { opacity: 0.45; }
</style>
