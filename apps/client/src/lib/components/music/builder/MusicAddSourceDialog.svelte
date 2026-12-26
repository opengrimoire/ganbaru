<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { onDestroy, tick, untrack } from "svelte";
  import MusicTabAccessGuide, { startsWithMusicTabAccess } from "$lib/components/music/MusicTabAccessGuide.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import MusicPlaylistReadGuide from "$lib/components/music/builder/MusicPlaylistReadGuide.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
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

  const LINK_PLACEHOLDERS = { youtube: "https://www.youtube.com/…", spotify: "https://open.spotify.com/…" } as const;

  const { t } = getLocalization();
  /** The service whose link the dialog takes, or null for a folder. */
  const service = $derived(kind === "local-root" ? null : kind);
  let localSelection = $state(untrack(() => localSource?.selection ?? null));
  let localRelationship = $state<MusicLocalSourceSelection["relationship"]>(untrack(() => localSource?.relationship ?? "separate"));
  let name = $state(untrack(() => localSource?.name ?? ""));
  let link = $state("");
  let preview = $state<MusicOnlineSourcePreview | null>(null);
  let error = $state<string | null>(null);
  let saving = $state(false);
  let resolveRequest = 0;
  let linkInput = $state<HTMLInputElement | null>(null);
  let skipButton = $state<HTMLButtonElement | null>(null);
  let content = $state<HTMLElement | null>(null);
  /** Whether the dialog shows how to turn on the service, before the link or after a read needed it. */
  let turningOnAccess = $state(untrack(() => kind !== "local-root" && startsWithMusicTabAccess(kind)));
  /** The kind of the typed link, or null while it is not a link of the service. */
  const linkKind = $derived(service && link.trim() ? controller.parseOnlineInput(service, link).source?.kind ?? null : null);
  const readsPlaylist = $derived(linkKind === "youtube-playlist" || linkKind === "spotify-playlist");
  /** Every Spotify link explains the read at once, and a YouTube playlist, which opens nothing in front, only follows it. */
  const showsPlaylistRead = $derived(!turningOnAccess && !preview && (service === "spotify" || readsPlaylist));
  /** Spotify needs the room of its guides from the start, so the dialog does not change its width between them. */
  const large = $derived(preview !== null || turningOnAccess || service === "spotify");
  const isPlaylist = $derived(preview?.kind === "youtube-playlist" || preview?.kind === "spotify-playlist");

  /** Every Spotify link is read in the browser, so only YouTube can go on without its access. */
  const hasActions = $derived(!service || (turningOnAccess ? service === "youtube" : preview !== null));

  function dialogTitle(): string {
    if (!service) return t("music.builder.localFolder");
    return turningOnAccess ? t(`music.tabAccess.${service}.title`) : t(`music.builder.${service}`);
  }

  /** Move on to the link, which keeps what was typed before the guide showed. */
  async function showLink(): Promise<void> {
    turningOnAccess = false;
    await tick();
    linkInput?.focus();
  }

  /** Return to the guide, with the focus inside the dialog so its keys keep working. */
  async function showAccessGuide(): Promise<void> {
    turningOnAccess = true;
    await tick();
    (skipButton ?? content)?.focus();
  }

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
    if (!service) return;
    const parsed = controller.parseOnlineInput(service, link);
    if (!parsed.source) {
      error = parsed.error;
      return;
    }
    const request = ++resolveRequest;
    error = null;
    preview = null;
    const resolved = await controller.resolveOnline(parsed.source);
    if (request !== resolveRequest) return;
    preview = resolved;
    // The browser came to the front to read a Spotify playlist, unless the person left it for something else.
    const browserInFront = resolved
      ? resolved.kind === "spotify-playlist" && resolved.readEnd !== "hidden"
      : parsed.source.kind === "spotify-playlist" && leftMusicTabInFront(controller.resolutionProgress);
    if (browserInFront) focusMusicWindow();
    if (!resolved && controller.resolutionNeedsAccess) await showAccessGuide();
    else if (!resolved) error = controller.resolutionError;
    else if (!name.trim()) name = resolved.title;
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

  /** Drop the preview and any resolution still running for the previous link. */
  function editLink(): void {
    stopResolving();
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
  title={dialogTitle()}
  titleId="music-add-source-title"
  size={large ? "large" : "small"}
  dismissDisabled={controller.busy || controller.resolving || saving}
  onDismiss={onClose}
  onClose={cancel}
  closeDisabled={controller.busy || saving}
  footer={hasActions ? actions : undefined}
>
  <div bind:this={content} class="source-dialog-scroll outline-none" tabindex="-1" data-add-source-kind={kind}>
    {#if !service}
      {#if localSelection}
        <div class="rounded-md bg-secondary/55 p-3">
          <p class="truncate text-sm font-medium" title={localSelection.folderPath}>{localSelection.displayName ?? localSelection.folderPath.split(/[\\/]/).filter(Boolean).at(-1)}</p>
          <p class="mt-1 text-xs text-muted-foreground">{t("music.builder.previewFound", localSelection.tracks.length)}</p>
          {#if localSelection.truncated}<p class="mt-2 text-xs leading-relaxed text-muted-foreground">{t("music.builder.previewTruncated")}</p>{/if}
        </div>
        {#if localRelationship === "duplicate"}<p class="mt-3 text-xs text-destructive">{t("music.builder.duplicateFolder")}</p>{:else if localRelationship !== "separate"}<p class="mt-3 text-xs text-destructive">{t("music.builder.nestedFolder")}</p>{/if}
        <button type="button" class="mt-3 text-xs font-medium text-primary hover:underline" onclick={() => { void chooseLocal(); }}>{t("music.builder.chooseDifferentFolder")}</button>
      {/if}
    {:else if turningOnAccess}
      <MusicTabAccessGuide {service} onGranted={() => { void showLink(); }} />
    {:else}
      <label class="block">
        <span class="sr-only">{t(`music.builder.${service}Link`)}</span>
        <span class="grid grid-cols-[minmax(0,1fr)_auto] gap-2 max-[480px]:grid-cols-1">
          <input data-dialog-autofocus bind:this={linkInput} bind:value={link} oninput={editLink} class="source-input field min-w-0" placeholder={LINK_PLACEHOLDERS[service]} />
          <button type="button" onclick={() => { void resolveLink(); }} disabled={controller.resolving || !link.trim()} class="source-action h-(--control-height)">{#if controller.resolving}<LoaderCircle class="animate-spin motion-reduce:animate-none" size={15} />{:else}{t("music.builder.resolveLink")}{/if}</button>
        </span>
      </label>
      {#if preview}
        <div class="mt-4"><MusicOnlineSourcePreviewPanel {preview} onReadAgain={() => { void resolveLink(); }} /></div>
        {#if isPlaylist}<label class="mt-4 block"><span class="mb-1.5 block text-xs font-medium">{t("music.builder.sourceName")}</span><input bind:value={name} class="source-input field" maxlength="200" /></label>{/if}
        {#if isPlaylist && preview.duplicateCount > 0}<p class="mt-2 text-xs text-muted-foreground">{t("music.builder.knownDuplicates", preview.duplicateCount)}</p>{/if}
      {/if}
    {/if}
    {#if error}<Notice class="mt-3 text-sm" message={error} />{/if}
    {#if showsPlaylistRead}
      <MusicPlaylistReadGuide opensPage={service === "spotify"} reading={controller.resolving && readsPlaylist} progress={controller.resolutionProgress} />
    {/if}
  </div>
</MusicBuilderDialog>

{#snippet actions()}
  {#if kind === "local-root"}
    <button type="button" onclick={() => { void saveLocal(); }} disabled={!localSelection || !name.trim() || localRelationship === "duplicate" || saving} class="source-save">{t("music.builder.saveAndScan")}</button>
  {:else if turningOnAccess}
    <button bind:this={skipButton} type="button" onclick={() => { void showLink(); }} class="source-skip">{t("music.tabAccess.skip")}</button>
  {:else}
    <button type="button" onclick={() => { void saveOnline(); }} disabled={saving} class="source-save">{t("music.builder.addToLibrary")}</button>
  {/if}
{/snippet}

<style>
  .source-dialog-scroll { scrollbar-width: thin; scrollbar-color: color-mix(in srgb, var(--foreground) 18%, transparent) transparent; }
  .source-action { border-radius: var(--floating-item-radius); }
  .source-input { width: 100%; padding-inline: 0.75rem; color: var(--foreground); font-size: calc(0.875rem * var(--type-scale)); }
  .source-action, .source-save, .source-skip { display: inline-flex; align-items: center; justify-content: center; gap: 0.35rem; border: 1px solid var(--border); padding-inline: 0.95rem; font-size: calc(0.875rem * var(--type-scale)); font-weight: 500; white-space: nowrap; }
  .source-action { background: var(--primary); color: var(--primary-foreground); }
  .source-save, .source-skip { min-height: var(--control-height); border-radius: 0.375rem; }
  .source-save { background: var(--primary); color: var(--primary-foreground); }
  .source-skip { background: var(--card); color: var(--foreground); }
  .source-skip:hover { background: var(--accent); }
  .source-action:disabled, .source-save:disabled { opacity: 0.45; }
</style>
