import { mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { gzipSync } from "node:zlib";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { sourceDigest } from "../codegen/pinned-sources.mjs";
import { SPEECH_MODELS, ensureSpeechModels, unpackModel } from "./speech-models.mjs";

const contents = Buffer.from("model bytes");
const archive = gzipSync(contents);
const model = {
  file: "a.tzf",
  url: "https://example.org/a.tzf.gz",
  downloadSha256: sourceDigest(archive),
  downloadBytes: archive.byteLength,
  sha256: sourceDigest(contents),
  bytes: contents.byteLength,
};

describe("speech models", () => {
  let directory = "";

  beforeEach(async () => {
    directory = await mkdtemp(path.join(tmpdir(), "ganbaru-speech-models-"));
  });

  afterEach(async () => {
    await rm(directory, { recursive: true, force: true });
  });

  it("downloads a missing or damaged model and keeps a correct one", async () => {
    const requests = [];
    const download = async (url, limit) => {
      requests.push([url, limit]);
      return archive;
    };
    expect(await ensureSpeechModels(directory, [model], download)).toEqual(["a.tzf"]);
    expect(await ensureSpeechModels(directory, [model], download)).toEqual([]);
    await writeFile(path.join(directory, model.file), "damaged");
    expect(await ensureSpeechModels(directory, [model], download)).toEqual(["a.tzf"]);
    expect(await readFile(path.join(directory, model.file))).toEqual(contents);
    expect(requests).toEqual([[model.url, model.downloadBytes], [model.url, model.downloadBytes]]);
  });

  it("installs nothing when the download is not the pinned one", async () => {
    const download = async () => gzipSync(Buffer.from("other bytes"));
    await expect(ensureSpeechModels(directory, [model], download)).rejects.toThrow("SHA-256");
    expect(await readdir(directory)).toEqual([]);
  });

  it("refuses an archive that unpacks to other or longer contents", () => {
    expect(() => unpackModel({ ...model, sha256: "0".repeat(64) }, archive)).toThrow("a.tzf has SHA-256");
    expect(() => unpackModel({ ...model, bytes: 3 }, archive)).toThrow();
  });

  it("pins every model to a full digest at a fixed revision", () => {
    for (const { url, downloadSha256, sha256 } of SPEECH_MODELS) {
      expect(url).toMatch(/^https:\/\/huggingface\.co\/TelegramMessenger\/TinyASR\/resolve\/[0-9a-f]{40}\//u);
      expect(downloadSha256).toMatch(/^[0-9a-f]{64}$/u);
      expect(sha256).toMatch(/^[0-9a-f]{64}$/u);
    }
  });
});
