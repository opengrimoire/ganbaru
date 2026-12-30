<!--
  @component
  Shows the artwork of the track that Review plays, and is where its video appears.
-->
<script lang="ts">
  import Disc3 from "@lucide/svelte/icons/disc-3";
  import type { MusicItemListEntry } from "$lib/music/library/contracts";
  import { isOnlineMusicSourceKind } from "$lib/music/online-eligibility";
  import type { getMusicPlayer } from "$lib/stores/music-player.svelte";

  let {
    item,
    player,
    ready,
    artworkUrl,
    surfaceOwner,
    surfacePriority,
    active = true,
    dialog = false,
  }: {
    item: MusicItemListEntry;
    player: ReturnType<typeof getMusicPlayer>;
    /** Whether the player holds this track. */
    ready: boolean;
    /** Artwork that was loaded before the player holds the track. */
    artworkUrl: string | null;
    /** Name of this place among the ones that can show the video. */
    surfaceOwner: string;
    /** The place with the highest priority shows the video. */
    surfacePriority: number;
    active?: boolean;
    /** Whether a dialog shows it, where the window decides its size instead of a container. */
    dialog?: boolean;
  } = $props();

  let surface = $state<HTMLElement | null>(null);

  $effect(() => {
    if (!active || !surface) return;
    return player.claimSurface(surfaceOwner, surface, surfacePriority);
  });
</script>

<div bind:this={surface} class:review-media-dialog={dialog} class:review-media-youtube={item.sourceKind === "youtube-video"} class="review-media relative grid h-28 w-28 shrink-0 place-items-center overflow-hidden rounded-xl">
  {#if isOnlineMusicSourceKind(item.sourceKind)}
    {#if artworkUrl}
      <img src={artworkUrl} alt="" class="absolute inset-0 h-full w-full object-contain" draggable="false" />
    {:else if !player.currentSource || !ready}
      {@render placeholder()}
    {/if}
  {:else if !player.localHasVideo}
    {#if artworkUrl}
      <img src={artworkUrl} alt="" class="absolute inset-0 h-full w-full object-contain" draggable="false" onload={() => player.handleArtworkLoaded()} />
    {:else if ready && player.currentArtworkUrl}
      <img src={player.currentArtworkUrl} alt="" class="absolute inset-0 h-full w-full object-contain" draggable="false" onload={() => player.handleArtworkLoaded()} onerror={() => player.handleArtworkError()} />
    {:else}
      {@render placeholder()}
    {/if}
  {:else if !player.currentSource || !ready}
    {@render placeholder()}
  {/if}
</div>

{#snippet placeholder()}
  <div class="grid h-full w-full place-items-center rounded-xl bg-primary/10 text-primary">
    <Disc3 size={38} strokeWidth={1.3} />
  </div>
{/snippet}

<style>
  .review-media-youtube { width: calc(7rem * 16 / 9); }
  @media (width < 480px) {
    .review-media-dialog { height: 5rem; width: 5rem; }
    .review-media-dialog.review-media-youtube { height: calc(6.6667rem * 9 / 16); width: 6.6667rem; }
  }
  @container (width < 620px) {
    .review-media-youtube { height: calc(9.3333rem * 9 / 16); width: 9.3333rem; }
  }
  @container (width < 380px) {
    .review-media { height: 5rem; width: 5rem; }
    .review-media-youtube { height: calc(6.6667rem * 9 / 16); width: 6.6667rem; }
  }
</style>
