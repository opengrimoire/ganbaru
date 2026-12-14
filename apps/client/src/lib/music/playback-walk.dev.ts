/**
 * Temporary development check: plays the tracks of every playlist one after another and compares what is on screen
 * with the cover or video each track should show. It starts from a key in development builds only.
 */
import { registerMediaFile, registerTrackArtwork } from "$lib/api/music";
import { getMusicPlaylistPlaybackEntries, getMusicPlaylistSummaries } from "$lib/api/music-library";
import { localFileSourceFromPath } from "$lib/music/sources";
import { getMusicSourcesController } from "$lib/music/sources/controller.svelte";
import { getMusicPlayer } from "$lib/stores/music-player.svelte";

/** The native session records no listening statistics for a queue with this name in development builds. */
const WALK_QUEUE_NAME = "Playback walk";
const QUEUE_ID = "playback-walk";
const VIDEO_EXTENSIONS = new Set(["mp4", "m4v", "mkv", "webm", "mov", "avi", "ogv"]);
const POLL_MS = 25;
const TRACK_LIMIT_MS = 8_000;
const HOLD_MS = 250;
const LONG_HOLD_MS = 900;
const SLOW_MS = 1_500;
/** A previous cover that stays about this long ended through its time limit, so its load signal was lost. */
const SWAP_LIMIT_HINT_MS = 500;
const PLAYLIST_PAGE = 200;
const RAPID_ROUNDS = 15;
const RAPID_SELECTIONS = 5;
const RAPID_GAP_MS = 120;
const SWITCH_ROUNDS = 12;
/** Registrations of this generation never outlive those of the player. */
const PROBE_GENERATION = 1;

interface WalkTrack {
  itemId: string;
  relativePath: string;
  isVideo: boolean;
  hasLibraryCover: boolean;
}

interface WalkReport {
  checked: number;
  problems: string[];
  slow: string[];
  rescued: string[];
  withoutCover: Set<string>;
}

class WalkStopped extends Error {}

let isRunning = false;
let stopRequested = false;

const player = getMusicPlayer();

function wait(ms: number): Promise<void> {
  if (stopRequested) return Promise.reject(new WalkStopped());
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function createPanel() {
  const panel = document.createElement("div");
  panel.style.cssText = "position:fixed;left:12px;bottom:12px;z-index:2147483647;max-width:min(520px,90vw);padding:10px;"
    + "border-radius:8px;background:#111;color:#eee;font:12px/1.4 monospace;white-space:pre-wrap;user-select:text";
  for (const type of ["pointerdown", "mousedown", "click", "keydown"]) {
    panel.addEventListener(type, (event) => event.stopPropagation());
  }
  const status = document.createElement("div");
  panel.append(status);
  document.body.append(panel);
  return {
    show(text: string): void { status.textContent = text; },
    finish(summary: string, report: string): void {
      status.textContent = summary;
      const details = document.createElement("textarea");
      details.readOnly = true;
      details.value = report;
      details.style.cssText = "display:block;width:100%;height:160px;margin:8px 0;background:#000;color:#eee;font:11px monospace";
      const copy = document.createElement("button");
      copy.textContent = "Copy report";
      copy.onclick = () => {
        details.select();
        navigator.clipboard.writeText(report).then(() => { copy.textContent = "Copied"; }, () => document.execCommand("copy"));
      };
      const close = document.createElement("button");
      close.textContent = "Close";
      close.style.marginLeft = "12px";
      close.onclick = () => panel.remove();
      panel.append(details, copy, close);
    },
  };
}

async function refreshFolders(show: (text: string) => void): Promise<void> {
  show("Refreshing the local folders...");
  const sources = getMusicSourcesController();
  await sources.load();
  const localIds = sources.collections.filter((collection) => collection.kind === "local-root").map((collection) => collection.id);
  const statuses = await sources.runRefresh(sources.prepareRefresh(localIds), false);
  const failed = statuses.filter((status) => status.state === "failed" || status.state === "cancelled");
  if (failed.length > 0) throw new Error(`A folder refresh ended as ${failed.map((status) => status.state).join(", ")}.`);
}

async function loadTracks(): Promise<WalkTrack[]> {
  const tracks = new Map<string, WalkTrack>();
  const playlists = await getMusicPlaylistSummaries(Date.now(), 0, PLAYLIST_PAGE);
  for (const playlist of playlists) {
    if (playlist.totalCount === 0) continue;
    for (const entry of await getMusicPlaylistPlaybackEntries(playlist.id, Date.now())) {
      if (entry.sourceKind !== "local-file" || entry.relativePath === null) continue;
      const extension = entry.relativePath.split(".").pop()?.toLowerCase() ?? "";
      tracks.set(entry.itemId, {
        itemId: entry.itemId,
        relativePath: entry.relativePath,
        isVideo: VIDEO_EXTENSIONS.has(extension),
        hasLibraryCover: entry.originalArtworkIdentity !== null || entry.artworkOverride !== null,
      });
    }
  }
  return [...tracks.values()];
}

/** One track per folder, file type, and cover presence. */
function sampleTracks(tracks: WalkTrack[]): WalkTrack[] {
  const groups = new Map<string, WalkTrack>();
  for (const track of tracks) {
    const folder = track.relativePath.slice(0, track.relativePath.lastIndexOf("/") + 1);
    const extension = track.relativePath.split(".").pop()?.toLowerCase() ?? "";
    const key = JSON.stringify([folder, extension, track.hasLibraryCover]);
    if (!groups.has(key)) groups.set(key, track);
  }
  return [...groups.values()];
}

/** Spreads the videos between the audio tracks, so both directions of the change are covered. */
function interleave(tracks: WalkTrack[]): WalkTrack[] {
  const videos = tracks.filter((track) => track.isVideo);
  const audio = tracks.filter((track) => !track.isVideo);
  const ratio = videos.length / Math.max(1, tracks.length);
  const result: WalkTrack[] = [];
  let due = 0;
  while (videos.length > 0 || audio.length > 0) {
    due += ratio;
    const useVideo = audio.length === 0 || (videos.length > 0 && due >= 1);
    if (useVideo) due -= 1;
    const next = (useVideo ? videos : audio).shift();
    if (next) result.push(next);
  }
  return result;
}

interface ExpectedVisual {
  coverUrl: string | null;
  videoUrl: string | null;
}

async function expectedVisual(track: WalkTrack, index: number): Promise<ExpectedVisual> {
  const source = player.queue[index];
  if (source?.kind !== "local-file") throw new Error("The queue entry is not a local file");
  if (track.isVideo) return { coverUrl: null, videoUrl: await registerMediaFile(source.path, PROBE_GENERATION) };
  return { coverUrl: await registerTrackArtwork(source.path, source.artworkPath, PROBE_GENERATION), videoUrl: null };
}

function isAtSurfaceCenter(element: Element, surface: HTMLElement): boolean {
  const center = surface.getBoundingClientRect();
  const x = center.left + center.width / 2;
  const y = center.top + center.height / 2;
  const rect = element.getBoundingClientRect();
  return rect.width > 1 && rect.height > 1 && rect.left <= x && rect.right >= x && rect.top <= y && rect.bottom >= y;
}

/** Describes what is wrong on screen for a track, or `null` when its cover or video shows. */
function visualProblem(track: WalkTrack, expected: ExpectedVisual): string | null {
  const surface = player.surfaceElement;
  if (!surface || document.visibilityState !== "visible") return "the player is not visible";
  if (player.currentSavedItemId !== track.itemId) return "the player is on another track";
  if (player.snapshot.error) return `playback error: ${JSON.stringify(player.snapshot.error)}`;
  if (player.snapshot.status !== "playing") return `the player is ${player.snapshot.status}`;
  const host = document.querySelector(".music-playback-host");
  if (!host) return "there is no playback host";
  if (host.querySelector("img")) return "the previous cover is still on top";
  const video = host.querySelector("video");
  if (expected.videoUrl !== null) {
    if (!video) return "there is no video element";
    if (video.src !== expected.videoUrl) return "the video element holds another file";
    if (!isAtSurfaceCenter(video, surface)) return "the video is off the player surface";
    if (video.videoWidth === 0 || video.readyState < HTMLMediaElement.HAVE_CURRENT_DATA) return "the video has no frame";
    if (getComputedStyle(video).opacity !== "1") return "the video is transparent";
    if (video.paused || video.currentTime === 0) return "the video does not advance";
    if (surface.querySelector("img")) return "a cover shows behind the video";
    return null;
  }
  if (isAtSurfaceCenter(host, surface)) return "the playback host covers the cover";
  const image = surface.querySelector("img");
  if (expected.coverUrl === null) {
    if (image) return "a cover shows for a track without one";
    return track.hasLibraryCover ? "the library has a cover that does not load" : null;
  }
  if (!image) return "no cover shows";
  if (image.src !== expected.coverUrl) return "the cover of another track shows";
  if (!image.complete || image.naturalWidth === 0) return "the cover is not decoded";
  if (!isAtSurfaceCenter(image, surface)) return "the cover is off the player surface";
  const hit = document.elementFromPoint(
    surface.getBoundingClientRect().left + surface.clientWidth / 2,
    surface.getBoundingClientRect().top + surface.clientHeight / 2,
  );
  return hit && surface.contains(hit) ? null : "something covers the cover";
}

async function check(track: WalkTrack, label: string, previous: string, holdMs: number, report: WalkReport): Promise<void> {
  report.checked += 1;
  const startedAt = performance.now();
  const fail = (reason: string) => report.problems.push(`[${label}] ${reason}\n    track:    ${track.relativePath}\n    previous: ${previous}`);
  let expected: ExpectedVisual | null = null;
  let settledAt: number | null = null;
  let overlapMs = 0;
  let problem: string | null = "the track never started";
  while (performance.now() - startedAt < TRACK_LIMIT_MS) {
    const index = player.activeQueueItemIds.indexOf(track.itemId);
    if (index >= 0 && player.currentQueueIndex === index) {
      try {
        expected ??= await expectedVisual(track, index);
      } catch (error) {
        fail(`its file or cover is refused: ${String(error)}`);
        return;
      }
      if (settledAt === null && player.artwork.phase === "settled") settledAt = performance.now();
      if (settledAt !== null && player.previousArtworkUrl !== null) overlapMs = performance.now() - settledAt;
      problem = visualProblem(track, expected);
      if (problem === null) break;
    }
    await wait(POLL_MS);
  }
  if (problem !== null || expected === null) {
    fail(problem ?? "the track never started");
    return;
  }
  const elapsed = Math.round(performance.now() - startedAt);
  if (elapsed > SLOW_MS) report.slow.push(`[${label}] ${elapsed} ms ${track.relativePath}`);
  if (overlapMs > SWAP_LIMIT_HINT_MS) report.rescued.push(`[${label}] ${track.relativePath}`);
  if (!track.isVideo && expected.coverUrl === null) report.withoutCover.add(track.relativePath);
  await wait(holdMs);
  const later = visualProblem(track, expected);
  if (later !== null) fail(`it showed, then: ${later}`);
}

function startQueue(tracks: WalkTrack[], selected: WalkTrack): Promise<boolean> {
  const entries = tracks.map(({ itemId, relativePath }) => ({ itemId, source: localFileSourceFromPath(relativePath), snoozed: false }));
  return player.loadSourceQueue(QUEUE_ID, WALK_QUEUE_NAME, entries, selected.itemId);
}

function select(track: WalkTrack): Promise<void> {
  return player.playQueueItem(player.activeQueueItemIds.indexOf(track.itemId));
}

function pick<Item>(items: Item[]): Item {
  return items[Math.floor(Math.random() * items.length)];
}

async function walk(tracks: WalkTrack[], report: WalkReport, show: (text: string) => void): Promise<void> {
  let previous = "(start)";
  const playable: WalkTrack[] = [];
  await startQueue(tracks, tracks[0]);
  for (const [index, track] of tracks.entries()) {
    show(`Track ${index + 1} of ${tracks.length}, ${report.problems.length} problems\n${track.relativePath}\nF9 stops`);
    if (index > 0) await select(track);
    const problemsBefore = report.problems.length;
    await check(track, "in order", previous, HOLD_MS, report);
    if (report.problems.length === problemsBefore) playable.push(track);
    previous = track.relativePath;
  }
  if (playable.length < 2) return;
  for (let round = 1; round <= RAPID_ROUNDS; round += 1) {
    show(`Fast changes ${round} of ${RAPID_ROUNDS}, ${report.problems.length} problems\nF9 stops`);
    let last = pick(playable);
    for (let selection = 0; selection < RAPID_SELECTIONS; selection += 1) {
      previous = last.relativePath;
      last = pick(playable);
      void select(last).catch((error: unknown) => report.problems.push(`[fast changes] ${String(error)}`));
      await wait(RAPID_GAP_MS);
    }
    await check(last, "fast changes", previous, LONG_HOLD_MS, report);
  }
  const halves = [playable.filter((_, index) => index % 2 === 0), playable.filter((_, index) => index % 2 === 1)];
  for (let round = 1; round <= SWITCH_ROUNDS; round += 1) {
    show(`Pause and change of playlist ${round} of ${SWITCH_ROUNDS}, ${report.problems.length} problems\nF9 stops`);
    const queue = halves[round % 2];
    const track = pick(queue);
    await player.pausePlayback();
    await wait(HOLD_MS);
    await startQueue(queue, track);
    await check(track, "playlist change", "(paused track of another playlist)", HOLD_MS, report);
    await player.pausePlayback();
    await wait(HOLD_MS);
    await player.playPlayback();
    await check(track, "pause and play", track.relativePath, LONG_HOLD_MS, report);
  }
}

function formatReport(report: WalkReport): string {
  const section = (title: string, lines: string[]) => `${title}: ${lines.length}\n${lines.map((line) => `  ${line}`).join("\n")}`;
  return [
    `Checks: ${report.checked}`,
    section("Problems", report.problems),
    section("Slower than 1.5 s", report.slow),
    section("Previous cover ended by its time limit", report.rescued),
    section("Tracks without a cover", [...report.withoutCover].sort()),
  ].join("\n\n");
}

/** Starts the walk, or stops the running one. `everything` plays all tracks instead of one per folder and file type. */
export async function togglePlaybackWalk(everything: boolean): Promise<void> {
  if (isRunning) {
    stopRequested = true;
    return;
  }
  isRunning = true;
  stopRequested = false;
  const panel = createPanel();
  const report: WalkReport = { checked: 0, problems: [], slow: [], rescued: [], withoutCover: new Set() };
  const restored = { playlistId: player.activePlaylistId, itemId: player.currentSavedItemId };
  const wasMuted = player.muted;
  let outcome = "Finished";
  let hasStarted = false;
  try {
    if (!player.surfaceElement || player.playsInOtherWindow) throw new Error("Open Music in the main window first, then press F9 again.");
    if (player.contextOwner === "pomodoro" || player.contextOwner === "calendar-event") {
      throw new Error("Stop the Focus session first, then press F9 again.");
    }
    await refreshFolders(panel.show);
    const all = await loadTracks();
    if (all.length === 0) throw new Error("No playlist has local tracks.");
    hasStarted = true;
    if (!wasMuted) await player.toggleMute();
    await walk(interleave(everything ? all : sampleTracks(all)), report, panel.show);
  } catch (error) {
    outcome = error instanceof WalkStopped ? "Stopped" : `Stopped by an error: ${error instanceof Error ? error.message : JSON.stringify(error)}`;
  } finally {
    stopRequested = false;
    if (hasStarted) {
      try {
        if (!wasMuted && player.muted) await player.toggleMute();
      } catch (error) {
        outcome += `\nThe sound is still muted: ${String(error)}`;
      }
      try {
        if (restored.playlistId) {
          await player.loadSavedPlaylist(restored.playlistId, "", [], false, "off", false, {
            autoplay: false, ...(restored.itemId ? { explicitItemId: restored.itemId } : {}),
          });
        } else await player.stopPlayback();
      } catch (error) {
        outcome += `\nThe previous playlist was not restored: ${String(error)}`;
      }
    }
    isRunning = false;
    const text = `${outcome}\n\n${formatReport(report)}`;
    console.info(text);
    panel.finish(
      `${outcome}. ${report.checked} checks, ${report.problems.length} problems, ${report.slow.length} slow, `
        + `${report.withoutCover.size} tracks without a cover.`,
      text,
    );
  }
}
