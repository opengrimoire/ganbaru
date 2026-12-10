<script lang="ts">
  import { onMount } from "svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CirclePlus from "@lucide/svelte/icons/circle-plus";
  import ListTodo from "@lucide/svelte/icons/list-todo";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import MusicPlaylistIcon from "$lib/components/music/builder/MusicPlaylistIcon.svelte";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import {
    bulkEditMusicMemberships,
    getMusicMembershipMatrix,
    getMusicPlaylistSummaries,
  } from "$lib/api/music-library";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { musicErrorMessage } from "$lib/music/user-errors";
  import { notifyMusicLibraryChanged } from "$lib/music/library/events";
  import type { MusicPlaylistSummary } from "$lib/music/library/contracts";
  import { sortReviewPlaylists } from "$lib/music/review";
  import { systemMusicPlaylistName } from "$lib/music/playlists/system";
  import { getMusicPlayer } from "$lib/stores/music-player.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { keepInViewport } from "$lib/utils/keep-in-viewport";
  import { MUSIC_MOBILE_ICON_BUTTON, MUSIC_MOBILE_ICON_SIZE, MUSIC_MOBILE_ICON_STROKE } from "./mobile/controls";

  let { onOpenBuilder, active = true, mobile = false }: {
    onOpenBuilder: (itemId: string | null) => void;
    active?: boolean;
    /** Whether the phone player shows it: a bare add icon whose playlists open in a bottom sheet. */
    mobile?: boolean;
  } = $props();

  const { t } = getLocalization();
  const player = getMusicPlayer();
  const playlistPageSize = 500;
  let root = $state<HTMLElement | null>(null);
  let trigger = $state<HTMLButtonElement | null>(null);
  let open = $state(false);
  let loading = $state(false);
  let saving = $state(false);
  let error = $state<string | null>(null);
  let playlists = $state<MusicPlaylistSummary[]>([]);
  let savedIds = $state<Set<string>>(new Set());
  let draftIds = $state<Set<string>>(new Set());
  let generation = 0;
  /** The membership save still in flight, which a reopened menu waits for so it never reads memberships from before it. */
  let pendingSave: Promise<void> | null = null;

  const queueIndex = $derived(player.currentQueueIndex);
  const itemId = $derived(queueIndex >= 0 ? player.activeQueueItemIds[queueIndex] ?? null : null);
  const available = $derived(Boolean(player.currentSource && itemId));
  const sortedPlaylists = $derived(sortReviewPlaylists(playlists, ""));
  const changed = $derived(savedIds.size !== draftIds.size || [...savedIds].some((id) => !draftIds.has(id)));

  $effect(() => {
    itemId;
    close();
  });

  $effect(() => {
    if (!active) close();
  });

  onMount(() => {
    const pointer = (event: PointerEvent) => {
      if (!active || !open || !(event.target instanceof Node) || !root || root.contains(event.target)) return;
      if (event.target instanceof Element && event.target.closest("[data-app-floating-surface]")) return;
      close();
    };
    const key = (event: KeyboardEvent) => {
      if (!active || !open || mobile || event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      close();
      trigger?.focus();
    };
    window.addEventListener("pointerdown", pointer);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("pointerdown", pointer);
      window.removeEventListener("keydown", key, true);
    };
  });

  function close(): void {
    generation += 1;
    open = false;
  }

  async function loadPlaylists(targetItemId: string): Promise<void> {
    const request = ++generation;
    loading = true;
    error = null;
    playlists = [];
    try {
      const now = Date.now();
      const summaries: MusicPlaylistSummary[] = [];
      if (pendingSave) await pendingSave;
      if (request !== generation) return;
      const matrix = await getMusicMembershipMatrix([targetItemId]);
      for (let offset = 0; ; offset += playlistPageSize) {
        const page = await getMusicPlaylistSummaries(now, offset, playlistPageSize);
        summaries.push(...page);
        if (page.length < playlistPageSize) break;
      }
      if (!open || request !== generation || itemId !== targetItemId) return;
      playlists = summaries;
      savedIds = new Set(matrix.map((entry) => entry.playlistId));
      draftIds = new Set(savedIds);
    } catch (cause) {
      if (open && request === generation && itemId === targetItemId) error = musicErrorMessage(cause, t("music.errors.playlistsLoadFailed"));
    } finally {
      if (request === generation) loading = false;
    }
  }

  function activate(): void {
    if (!available || !itemId) {
      onOpenBuilder(null);
      return;
    }
    if (open) {
      close();
      return;
    }
    open = true;
    void loadPlaylists(itemId);
  }

  function togglePlaylist(playlistId: string): void {
    if (loading || saving) return;
    const next = new Set(draftIds);
    if (next.has(playlistId)) next.delete(playlistId);
    else next.add(playlistId);
    draftIds = next;
  }

  function save(): Promise<void> {
    const task = saveMemberships();
    pendingSave = task;
    void task.then(() => { if (pendingSave === task) pendingSave = null; });
    return task;
  }

  async function saveMemberships(): Promise<void> {
    const targetItemId = itemId;
    if (!targetItemId || !changed || loading || saving) return;
    const addPlaylistIds = [...draftIds].filter((id) => !savedIds.has(id));
    const removePlaylistIds = [...savedIds].filter((id) => !draftIds.has(id));
    const request = generation;
    saving = true;
    error = null;
    try {
      await bulkEditMusicMemberships({
        actionId: crypto.randomUUID(),
        itemIds: [targetItemId],
        addPlaylistIds,
        removePlaylistIds,
        weightPlaylistIds: [],
        weight: null,
        updatedAtMs: Date.now(),
      });
      notifyMusicLibraryChanged();
      if (open && request === generation && itemId === targetItemId) {
        savedIds = new Set(draftIds);
        close();
        trigger?.focus();
      }
    } catch (cause) {
      if (open && request === generation && itemId === targetItemId) error = musicErrorMessage(cause, t("music.errors.membershipSaveFailed"));
      else console.error("Could not save playlists for the previous track", cause);
    } finally {
      saving = false;
    }
  }

  function openBuilder(): void {
    const targetItemId = itemId;
    close();
    onOpenBuilder(targetItemId);
  }
</script>

{#snippet playlistRows()}
  {#if loading}
    <Loading layout="rows" rows={3} label={t("music.itemMenu.loading")} />
  {:else if error && playlists.length === 0}
    <Notice layout="fill" class="text-panel-detail" message={error} onRetry={() => (itemId ? loadPlaylists(itemId) : undefined)} />
  {:else if playlists.length === 0}
    <p class="px-2 py-5 text-muted-foreground">{t("music.itemMenu.noPlaylists")}</p>
  {:else}
    {#each sortedPlaylists as playlist (playlist.id)}
      {@const selected = draftIds.has(playlist.id)}
      <label class={cn("menu-item", saving ? "cursor-wait" : "cursor-pointer")}>
        <span class="grid h-6 w-6 shrink-0 place-items-center"><MusicPlaylistIcon icon={playlist.icon} size={15} /></span>
        <span class="min-w-0 flex-1 truncate">{systemMusicPlaylistName(playlist.id, playlist.name, t)}</span>
        <Checkbox checked={selected} disabled={saving} onChange={() => togglePlaylist(playlist.id)} label={selected ? t("music.builder.removeFromPlaylist", playlist.name) : t("music.builder.addToPlaylist", playlist.name)} />
      </label>
    {/each}
  {/if}
{/snippet}

{#snippet footer()}
  <div class="flex shrink-0 items-center justify-between gap-2 border-t border-border p-1.5">
    <button type="button" onclick={openBuilder} class={cn("inline-flex items-center gap-0.5 rounded-floating-item px-2 font-medium text-muted-foreground hover:bg-accent hover:text-foreground", mobile ? "h-11" : "h-8")}>{t("music.itemMenu.openInBuilder")}<ChevronRight size={13} /></button>
    <button type="button" onclick={() => { void save(); }} disabled={!changed || loading || saving} class={cn("inline-flex min-w-16 items-center justify-center rounded-floating-item bg-primary px-3 font-semibold text-primary-foreground disabled:cursor-not-allowed disabled:bg-secondary disabled:text-muted-foreground", mobile ? "h-11" : "h-8")}>{#if saving}<LoaderCircle class="animate-spin motion-reduce:animate-none" size={14} strokeWidth={2.5} />{:else}{t("common.save")}{/if}</button>
  </div>
{/snippet}

<div bind:this={root} class="relative">
  <button
    bind:this={trigger}
    type="button"
    onclick={activate}
    class={mobile ? MUSIC_MOBILE_ICON_BUTTON : "inline-flex h-9 w-9 items-center justify-center rounded-md bg-secondary text-secondary-foreground transition-colors hover:bg-accent"}
    aria-label={available ? t("music.itemMenu.actions") : t("music.playlistBuilder")}
    aria-expanded={open}
    aria-haspopup={available ? "dialog" : undefined}
    data-music-current-item-menu
  >{#if mobile}<CirclePlus size={MUSIC_MOBILE_ICON_SIZE} strokeWidth={MUSIC_MOBILE_ICON_STROKE} />{:else}<ListTodo size={15} />{/if}</button>
  {#if open && mobile}
    <BottomSheet label={t("music.itemMenu.actions")} onClose={close}>
      <div class="flex min-h-0 flex-col">
        <h2 class="shrink-0 px-3 pb-1 pt-1 font-semibold">{t("music.launcher.playlists")}</h2>
        {#if error && playlists.length > 0}<Notice class="shrink-0 px-3 text-panel-detail" message={error} />{/if}
        <div class="surface-floating-body flex min-h-0 flex-col overflow-y-auto overscroll-contain">{@render playlistRows()}</div>
        {@render footer()}
      </div>
    </BottomSheet>
  {:else if open}
    <div use:keepInViewport role="dialog" aria-label={t("music.itemMenu.actions")} class="surface-floating absolute bottom-[calc(100%+0.45rem)] right-0 z-40 flex max-h-[calc(100vh-1rem)] w-floating-lg flex-col overflow-hidden">
      <h2 class="shrink-0 px-3 pb-1 pt-2.5 font-semibold">{t("music.launcher.playlists")}</h2>
      {#if error && playlists.length > 0}<Notice class="shrink-0 px-3 text-panel-detail" message={error} />{/if}
      <div use:scrollEdgeFadeAction class="surface-floating-body h-56 min-h-0 shrink overflow-y-auto" data-music-scrollable="true">{@render playlistRows()}</div>
      {@render footer()}
    </div>
  {/if}
</div>
