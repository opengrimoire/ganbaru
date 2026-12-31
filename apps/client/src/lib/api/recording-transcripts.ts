import { invoke } from "@tauri-apps/api/core";
import { mapDictationWords } from "$lib/api/dictation";
import { ensureDbUrl } from "$lib/api/db";
import type { DictationWord } from "$lib/dictation/types";

/** Reads the words this device recognized in a recording, or `null` before it did. */
export async function readRecordingTranscript(sha256: string): Promise<DictationWord[] | null> {
  const words = await invoke<unknown>("quick_notes_recording_transcript", { dbUrl: await ensureDbUrl(), sha256 });
  return words === null ? null : mapDictationWords(words, "recording transcript");
}

/** Keeps the words this device recognized in a recording, in place of earlier ones. */
export async function saveRecordingTranscript(sha256: string, words: readonly DictationWord[]): Promise<void> {
  await invoke("quick_notes_save_recording_transcript", { dbUrl: await ensureDbUrl(), sha256, words });
}
