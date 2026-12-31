<script lang="ts">
  import { overflowTooltip } from "$lib/utils/overflow-tooltip";
  import { onMount } from "svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import IconPicker from "$lib/components/icon-picker/IconPicker.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import MusicPlaylistIcon from "./MusicPlaylistIcon.svelte";
  import MusicBuilderDialog from "./MusicBuilderDialog.svelte";
  import MusicFileSyncSummary from "./MusicFileSyncSummary.svelte";
  import type { MusicPlaylistController, MusicPlaylistDraft } from "$lib/music/playlists/controller.svelte";
  import type { MusicPlaybackMode, MusicRepeatMode } from "$lib/music/library/contracts";

  let {
    controller,
    mode,
    onClose,
    onSaved,
    onDeleted = () => undefined,
    playlists = [],
    activeInPlayer = false,
  }: {
    controller: MusicPlaylistController;
    mode: "edit" | "duplicate" | "delete";
    onClose: () => void;
    onSaved: (playlistId: string) => void;
    onDeleted?: (replacementPlaylistId: string | null) => void;
    playlists?: import("$lib/music/library/contracts").MusicPlaylistSummary[];
    activeInPlayer?: boolean;
  } = $props();

  const { t } = getLocalization();
  let name = $state("");
  let icon = $state("lucide:list-music");
  let playbackMode = $state<MusicPlaybackMode>("shuffle");
  let repeatMode = $state<MusicRepeatMode>("all");
  let replacementPlaylistId = $state("");
  let syncFiles = $state(false);
  let step = $state<"form" | "confirm-sync">("form");
  const summary = $derived(playlists.find((entry) => entry.id === controller.detail?.id));
  /** A playlist of online tracks only has no files to sync. */
  const offersFileSync = $derived(mode === "edit" && (syncFiles || Boolean(controller.detail?.syncFiles) || !summary || summary.localCount > 0 || summary.onlineCount === 0));
  const replacementOptions = $derived([
    { value: "", label: t("music.builder.safeNoPlaylist") },
    ...playlists
      .filter((entry) => entry.id !== controller.detail?.id)
      .map((playlist) => ({ value: playlist.id, label: playlist.name })),
  ]);

  onMount(() => {
    const detail = controller.detail;
    if (detail) {
      name = mode === "duplicate" ? t("music.builder.playlistCopyName", detail.name) : detail.name;
      icon = detail.icon;
      playbackMode = detail.mixEnabled ? "mix" : detail.shuffleEnabled ? "shuffle" : "in-order";
      repeatMode = detail.repeatMode;
      syncFiles = detail.syncFiles;
      if (mode === "delete" && !controller.deleteImpact) void controller.inspectDelete();
    }
  });

  function title(): string {
    if (step === "confirm-sync") return t("music.builder.syncFilesTitle");
    if (mode === "edit") return t("music.builder.editPlaylistTitle");
    if (mode === "duplicate") return t("music.builder.duplicatePlaylistTitle");
    return t("music.builder.deletePlaylistTitle");
  }

  function setPlaybackMode(value: string): void {
    if (value === "in-order" || value === "shuffle" || value === "mix") playbackMode = value;
  }

  function setRepeatMode(value: string): void {
    if (value === "off" || value === "all" || value === "one") repeatMode = value;
  }

  async function save(): Promise<void> {
    if (mode === "delete") {
      const replacement = replacementPlaylistId || null;
      if (await controller.remove(replacement)) onDeleted(replacement);
      return;
    }
    const draft: MusicPlaylistDraft = {
      name, icon,
      shuffleEnabled: playbackMode !== "in-order",
      mixEnabled: playbackMode === "mix",
      repeatMode: playbackMode === "mix" ? "all" : repeatMode,
    };
    if (mode === "duplicate") {
      const playlistId = await controller.duplicate(name);
      if (playlistId) onSaved(playlistId);
      return;
    }
    if (step === "form" && syncFiles && !controller.detail?.syncFiles) {
      step = "confirm-sync";
      void controller.inspectFileSync();
      return;
    }
    // The file choice goes first: an Undo of the other fields then keeps it.
    if (!await controller.setFileSync(syncFiles)) return;
    if (await controller.update(draft) && controller.detail) onSaved(controller.detail.id);
  }
</script>

<MusicBuilderDialog
  title={title()}
  titleId="music-playlist-dialog-title"
  size="small"
  role={mode === "delete" || step === "confirm-sync" ? "alertdialog" : "dialog"}
  dismissDisabled={controller.saving}
  onDismiss={onClose}
>
    <div>
      {#if step === "confirm-sync"}
        <MusicFileSyncSummary read={controller.fileSyncSize} onRetry={() => { void controller.inspectFileSync(); }} />
      {:else if mode === "delete"}
        {#if controller.deleteImpact}
          <p class="text-xs leading-relaxed">{t("music.builder.deletePlaylistWarning", controller.detail?.name ?? "")}</p>
          <dl class="mt-3 grid grid-cols-2 border-y border-border py-2 text-xs sm:grid-cols-3">
            <div class="py-1"><dt class="text-muted-foreground">{t("music.builder.memberships")}</dt><dd class="font-semibold">{controller.deleteImpact.membershipCount}</dd></div>
            <div class="py-1"><dt class="text-muted-foreground">{t("music.builder.projectAssignments")}</dt><dd class="font-semibold">{controller.deleteImpact.projectFocusAssignmentCount + controller.deleteImpact.projectBreakAssignmentCount}</dd></div>
            <div class="py-1"><dt class="text-muted-foreground">{t("music.builder.eventAssignments")}</dt><dd class="font-semibold">{controller.deleteImpact.calendarAssignmentCount}</dd></div>
            <div class="py-1"><dt class="text-muted-foreground">{t("music.builder.contextAssignments")}</dt><dd class="font-semibold">{controller.deleteImpact.contextAssignmentCount}</dd></div>
            <div class="py-1"><dt class="text-muted-foreground">{t("music.builder.mediaFilesDeleted")}</dt><dd class="font-semibold">0</dd></div>
          </dl>
          <p class="mt-3 text-xs leading-relaxed text-warning">{t("music.builder.deleteAssignmentFallback")}</p>
          {#if activeInPlayer}<p class="mt-2 text-xs leading-relaxed text-muted-foreground">{t("music.builder.activePlaylistDeleteBehavior")}</p>{/if}
          {#if controller.deleteImpact.assignments.length > 0}
            <div class="mt-3 max-h-32 divide-y divide-border overflow-y-auto border-y border-border" data-music-scrollable="true">
              {#each controller.deleteImpact.assignments as assignment (`${assignment.kind}:${assignment.id}`)}
                <div class="flex min-w-0 items-center gap-2 py-2 text-xs"><span class="shrink-0 text-muted-foreground">{t(`music.builder.assignmentKind.${assignment.kind}`)}</span><span class="min-w-0 flex-1 truncate" use:overflowTooltip={assignment.label || assignment.id}>{assignment.label || assignment.id}</span></div>
              {/each}
            </div>
          {/if}
          {#if controller.deleteImpact.projectFocusAssignmentCount + controller.deleteImpact.projectBreakAssignmentCount + controller.deleteImpact.calendarAssignmentCount + controller.deleteImpact.contextAssignmentCount > 0}
            <label class="mt-3 block text-xs font-medium" for="music-delete-replacement">{t("music.builder.replacementPlaylist")}</label>
            <div class="mt-1.5"><Select inline value={replacementPlaylistId} options={replacementOptions} onChange={(value) => replacementPlaylistId = value} ariaLabel={t("music.builder.replacementPlaylist")} triggerProps={{ id: "music-delete-replacement" }} class="w-full" /></div>
          {/if}
        {:else}
          <div class="h-28 animate-pulse rounded-lg bg-secondary motion-reduce:animate-none"></div>
        {/if}
      {:else}
        <label class="block text-xs font-medium" for="music-playlist-name">{t("music.builder.playlistName")}</label>
        <div class="mt-1.5 flex items-center gap-2">
          {#if mode !== "duplicate"}
            <IconPicker value={icon} onChange={(value) => icon = value} ariaLabel={t("music.builder.selectPlaylistIcon")} showUpload={false}>
              {#snippet trigger({ open, toggle, panelId })}
                <button
                  type="button"
                  class={`grid size-(--control-height) shrink-0 place-items-center rounded-md bg-secondary text-foreground transition-colors hover:bg-accent ${open ? "bg-accent" : ""}`}
                  aria-label={t("music.builder.selectPlaylistIcon")}
                  aria-haspopup="dialog"
                  aria-expanded={open}
                  aria-controls={panelId}
                  onclick={toggle}
                >
                  <MusicPlaylistIcon {icon} size={18} strokeWidth={1.6} />
                </button>
              {/snippet}
            </IconPicker>
          {/if}
          <input data-dialog-autofocus id="music-playlist-name" bind:value={name} class="field min-w-0 flex-1 px-3 text-sm" />
        </div>
        {#if mode !== "duplicate"}
          <div class={playbackMode === "mix" ? "mt-4" : "mt-4 grid grid-cols-2 gap-3"}>
            <div class="min-w-0">
              <label class="block text-xs font-medium" for="music-playlist-playback">{t("music.playbackMode.label")}</label>
              <div class="mt-1.5"><Select inline value={playbackMode} options={[{ value: "in-order", label: t("music.playbackMode.in-order") }, { value: "shuffle", label: t("music.playbackMode.shuffle") }, { value: "mix", label: t("music.playbackMode.mix") }]} onChange={setPlaybackMode} ariaLabel={t("music.playbackMode.label")} triggerProps={{ id: "music-playlist-playback" }} class="w-full" /></div>
            </div>
            {#if playbackMode !== "mix"}
              <div class="min-w-0">
                <label class="block text-xs font-medium" for="music-playlist-repeat">{t("music.builder.repeatDefault")}</label>
                <div class="mt-1.5"><Select inline value={repeatMode} options={[{ value: "off", label: t("music.builder.repeatOff") }, { value: "all", label: t("music.builder.repeatAll") }, { value: "one", label: t("music.builder.repeatOne") }]} onChange={setRepeatMode} ariaLabel={t("music.builder.repeatDefault")} triggerProps={{ id: "music-playlist-repeat" }} class="w-full" /></div>
              </div>
            {/if}
          </div>
          {#if offersFileSync}
            <div class="mt-4 flex min-h-9 items-center justify-between gap-3">
              <div class="min-w-0">
                <p class="text-xs font-medium">{t("music.builder.syncFiles")}</p>
                {#if controller.detail?.syncFiles && !syncFiles}<p class="mt-0.5 text-xs text-muted-foreground">{t("music.builder.syncFilesOffHint")}</p>{/if}
              </div>
              <Switch checked={syncFiles} ariaLabel={t("music.builder.syncFiles")} disabled={controller.saving} onChange={(value) => syncFiles = value} />
            </div>
          {/if}
        {/if}
      {/if}
      {#if controller.error}<Notice class="mt-3 text-xs" message={controller.error} />{/if}
    </div>

    {#snippet footer()}
      <button type="button" onclick={step === "confirm-sync" ? () => { step = "form"; } : onClose} disabled={controller.saving} class="min-h-10 rounded-md border border-border bg-card px-3.5 py-2 text-sm font-medium hover:bg-accent disabled:opacity-50">{step === "confirm-sync" ? t("music.builder.syncFilesBack") : t("music.builder.cancel")}</button>
      <button type="button" onclick={() => { void save(); }} disabled={controller.saving || (mode !== "delete" && !name.trim()) || (mode === "delete" && !controller.deleteImpact) || (step === "confirm-sync" && controller.fileSyncSize?.phase !== "ready")} class={mode === "delete" ? "min-h-10 rounded-md border border-destructive bg-destructive px-3.5 py-2 text-sm font-medium text-destructive-foreground hover:bg-destructive/90 disabled:opacity-50" : "min-h-10 rounded-md border border-border bg-primary px-3.5 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-50"}>{mode === "delete" ? t("music.builder.deletePlaylist") : step === "confirm-sync" ? t("music.builder.syncFilesConfirm") : t("music.builder.savePlaylist")}</button>
    {/snippet}
</MusicBuilderDialog>
