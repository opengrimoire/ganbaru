import { Channel, invoke } from "@tauri-apps/api/core";
import { dbUrl } from "$lib/api/db";
import {
  parseMusicSoundscape,
  parseMusicSoundscapePreset,
  parseMusicSoundscapePresets,
  parseMusicSoundscapes,
  parseMusicSoundscapeSnapshot,
  parseMusicSoundscapeState,
  presetWriteWire,
  type MusicSoundscapeDefinition,
  type MusicSoundscapeLayerLevel,
  type MusicSoundscapePreset,
  type MusicSoundscapePresetWrite,
  type MusicSoundscapeSnapshot,
  type MusicSoundscapeStartRequest,
  type MusicSoundscapeState,
  type MusicSoundscapeStateWrite,
  type MusicSoundscapeWrite,
} from "$lib/music/soundscape/contracts";
import { toThousandths } from "$lib/music/thousandths";

export const getMusicSoundscapes = async (): Promise<MusicSoundscapeDefinition[]> => parseMusicSoundscapes(await invoke<unknown>("music_library_soundscapes", { dbUrl: dbUrl() }));
export const getMusicSoundscapePresets = async (): Promise<MusicSoundscapePreset[]> => parseMusicSoundscapePresets(await invoke<unknown>("music_library_soundscape_presets", { dbUrl: dbUrl() }));
export const upsertMusicSoundscapePreset = async (request: MusicSoundscapePresetWrite): Promise<MusicSoundscapePreset> => parseMusicSoundscapePreset(await invoke<unknown>("music_library_upsert_soundscape_preset", { dbUrl: dbUrl(), request: presetWriteWire(request) }));
export const removeMusicSoundscapePreset = (presetId: string, expectedVersion: number): Promise<void> => invoke("music_library_remove_soundscape_preset", { dbUrl: dbUrl(), presetId, expectedVersion });
export const upsertMusicSoundscape = async (request: MusicSoundscapeWrite): Promise<MusicSoundscapeDefinition> => parseMusicSoundscape(await invoke<unknown>("music_library_upsert_soundscape", { dbUrl: dbUrl(), request }));
export const removeMusicSoundscape = (soundscapeId: string, expectedVersion: number): Promise<void> => invoke("music_library_remove_soundscape", { dbUrl: dbUrl(), soundscapeId, expectedVersion });
export const getMusicSoundscapeState = async (): Promise<MusicSoundscapeState> => parseMusicSoundscapeState(await invoke<unknown>("music_library_soundscape_state", { dbUrl: dbUrl() }));
export const updateMusicSoundscapeState = async (request: MusicSoundscapeStateWrite): Promise<MusicSoundscapeState> => parseMusicSoundscapeState(await invoke<unknown>("music_library_update_soundscape_state", { dbUrl: dbUrl(), request }));
export const startSoundscape = async (request: MusicSoundscapeStartRequest): Promise<MusicSoundscapeSnapshot> => parseMusicSoundscapeSnapshot(await invoke<unknown>("music_soundscape_start", { request }));
export const pauseSoundscape = async (): Promise<MusicSoundscapeSnapshot> => parseMusicSoundscapeSnapshot(await invoke<unknown>("music_soundscape_pause"));
export const resumeSoundscape = async (): Promise<MusicSoundscapeSnapshot> => parseMusicSoundscapeSnapshot(await invoke<unknown>("music_soundscape_resume"));
export const stopSoundscape = async (): Promise<MusicSoundscapeSnapshot> => parseMusicSoundscapeSnapshot(await invoke<unknown>("music_soundscape_stop"));
/** Applies a preset level to the output that is playing, without saving it. */
export const setSoundscapePresetLevel = async (level: number): Promise<MusicSoundscapeSnapshot> => parseMusicSoundscapeSnapshot(await invoke<unknown>("music_soundscape_set_preset_level", { level }));
/** Saves a preset level multiplier as thousandths; the latest write wins instead of conflicting, because it follows a slider. */
export const saveMusicSoundscapePresetLevel = async (presetId: string, level: number, updatedAtMs: number): Promise<MusicSoundscapePreset> => parseMusicSoundscapePreset(await invoke<unknown>("music_library_set_soundscape_preset_level", { dbUrl: dbUrl(), presetId, levelMilli: toThousandths(level), updatedAtMs }));
/** Applies the level, variation, and pause of each layer to the output that is playing, in start order. */
export const setSoundscapeLevels = async (levels: MusicSoundscapeLayerLevel[]): Promise<MusicSoundscapeSnapshot> => parseMusicSoundscapeSnapshot(await invoke<unknown>("music_soundscape_set_levels", { levels }));
export const recoverSoundscape = async (): Promise<MusicSoundscapeSnapshot> => parseMusicSoundscapeSnapshot(await invoke<unknown>("music_soundscape_recover"));
export const getSoundscapeSnapshot = async (): Promise<MusicSoundscapeSnapshot> => parseMusicSoundscapeSnapshot(await invoke<unknown>("music_soundscape_snapshot"));

/**
 * Runs `onChange` whenever Android changes soundscape playback outside the webview, such as a
 * notification control, an audio focus change, or a lost output. Registering again replaces the
 * earlier listener; only Android answers this command.
 *
 * @param onChange - Called with no arguments when soundscape playback should be read again.
 */
export async function watchSoundscapeChanges(onChange: () => void): Promise<void> {
  const channel = new Channel<unknown>();
  channel.onmessage = () => onChange();
  await invoke("music_soundscape_watch", { onChange: channel });
}
