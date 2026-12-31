import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { readRecordingTranscript, saveRecordingTranscript } from "./recording-transcripts";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), Channel: class {} }));
vi.mock("$lib/api/db", () => ({ ensureDbUrl: async () => "sqlite:test" }));

const DIGEST = "a".repeat(64);
const WORD = { text: "Hola.", join: false, start: 0.5, end: 1 };

describe("recording transcripts", () => {
  beforeEach(() => { vi.mocked(invoke).mockReset(); });

  it("tells a recording without speech from one not recognized yet", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(null).mockResolvedValueOnce([]).mockResolvedValueOnce([WORD]);
    await expect(readRecordingTranscript(DIGEST)).resolves.toBeNull();
    await expect(readRecordingTranscript(DIGEST)).resolves.toEqual([]);
    await expect(readRecordingTranscript(DIGEST)).resolves.toEqual([WORD]);
    expect(invoke).toHaveBeenLastCalledWith("quick_notes_recording_transcript", { dbUrl: "sqlite:test", sha256: DIGEST });
  });

  it("rejects words without times", async () => {
    vi.mocked(invoke).mockResolvedValueOnce([{ text: "Hola.", join: false }]);
    await expect(readRecordingTranscript(DIGEST)).rejects.toThrow("recording transcript[0].start");
  });

  it("saves the words with their times", async () => {
    await saveRecordingTranscript(DIGEST, [WORD]);
    expect(invoke).toHaveBeenCalledWith("quick_notes_save_recording_transcript", {
      dbUrl: "sqlite:test",
      sha256: DIGEST,
      words: [WORD],
    });
  });
});
