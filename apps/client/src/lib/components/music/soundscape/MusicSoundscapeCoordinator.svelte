<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { watchSoundscapeChanges } from "$lib/api/soundscape";
  import { loadProjectIconsAhead } from "$lib/projects/icons/load-ahead";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getSoundscapeStore } from "$lib/stores/soundscape.svelte";
  import { getMusicPlayer } from "$lib/stores/music-player.svelte";
  import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";
  import { shouldRecoverSoundscapeOutput } from "$lib/music/soundscape/lifecycle";
  import { BUILD_PLATFORM } from "$lib/platform";

  /** Android plays on with the screen off, takes notification controls, and reopens lost output itself. */
  const nativePlayback = BUILD_PLATFORM === "android";
  const soundscape = getSoundscapeStore();
  const player = getMusicPlayer();
  const projects = useProjects();
  /** The icons of every sound and soundscape. Saving a level changes the entries but not this. */
  const iconNames = $derived(JSON.stringify([...soundscape.definitions, ...soundscape.presets].map((entry) => entry.icon)));
  $effect(() => {
    void iconNames;
    const customEmojis = projects.customEmojis;
    const names = untrack(() => [...soundscape.definitions, ...soundscape.presets].map((entry) => entry.icon));
    void loadProjectIconsAhead(names, customEmojis);
  });
  $effect(() => {
    const version = player.soundscapeVersion;
    if (version !== null && version !== undefined) void soundscape.refreshAcceptedOutput();
  });
  // Pausing or resuming Music can pause or resume the soundscape natively without a new version.
  const musicPaused = $derived(player.snapshot.status === "paused");
  let followedMusicPaused: boolean | null = null;
  $effect(() => {
    const paused = musicPaused;
    if (followedMusicPaused !== null && paused !== followedMusicPaused) void soundscape.refreshAcceptedOutput();
    followedMusicPaused = paused;
  });
  onMount(() => {
    let hiddenAt: number | null = null;
    const onVisibility = () => {
      if (document.visibilityState === "hidden") { hiddenAt = Date.now(); return; }
      const hiddenForMs = hiddenAt === null ? 0 : Math.max(0, Date.now() - hiddenAt);
      hiddenAt = null;
      if (shouldRecoverSoundscapeOutput({
        desiredPlaying: soundscape.persisted?.desiredPlaying ?? false,
        status: soundscape.snapshot.status,
        hiddenForMs,
        outputSurvivesHidden: nativePlayback,
      })) void soundscape.recover();
      else if (nativePlayback) void soundscape.refreshAcceptedOutput();
    };
    const unsubscribeVault = onActiveVaultIdentityChange((_previous, next) => { void soundscape.switchVault(next); });
    document.addEventListener("visibilitychange", onVisibility);
    void soundscape.initialize();
    if (nativePlayback) {
      watchSoundscapeChanges(() => { void soundscape.refreshAcceptedOutput(); })
        .catch((error: unknown) => console.warn("soundscape changes could not be watched", error));
    }
    return () => { unsubscribeVault(); document.removeEventListener("visibilitychange", onVisibility); };
  });
</script>
