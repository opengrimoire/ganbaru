import { randomUUID } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { gunzipSync } from "node:zlib";
import { sourceDigest } from "../codegen/pinned-sources.mjs";

/**
 * One model file that the apps bundle.
 *
 * @typedef {{
 *   file: string,
 *   url: string,
 *   downloadSha256: string,
 *   downloadBytes: number,
 *   sha256: string,
 *   bytes: number,
 * }} SpeechModel
 */

const REVISION = "0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239";
const SOURCE = `https://huggingface.co/TelegramMessenger/TinyASR/resolve/${REVISION}/models`;
const DOWNLOAD_TIMEOUT_MS = 10 * 60 * 1000;

/** The models of TinyASR for English, Spanish, Italian, and Portuguese speech and for telling languages apart, at one published revision. */
export const SPEECH_MODELS = /** @type {const} */ ([
  {
    file: "en-es-it-pt.tzf",
    url: `${SOURCE}/en-es-it-pt.tzf.gz`,
    downloadSha256: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
    downloadBytes: 32_201_841,
    sha256: "93d31b5893148bc52012611ad0075fd84d1b51eee5b32bac8fca39fa1c8afdf3",
    bytes: 36_923_569,
  },
  {
    file: "tinylid.bin",
    url: `${SOURCE}/tinylid.bin.gz`,
    downloadSha256: "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876",
    downloadBytes: 3_877_996,
    sha256: "fd4535843d26625a3267b5ca269e145007c62188da718672930bb409653e64bc",
    bytes: 4_443_098,
  },
  {
    file: "silero_vad.onnx",
    url: `${SOURCE}/silero_vad.onnx.gz`,
    downloadSha256: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
    downloadBytes: 1_936_861,
    sha256: "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31",
    bytes: 2_204_103,
  },
]);

/**
 * Checks that bytes are the pinned ones.
 *
 * @param {string} label What the bytes are, for the error.
 * @param {Uint8Array} bytes Bytes to check.
 * @param {string} expected Pinned SHA-256 digest.
 */
function requireDigest(label, bytes, expected) {
  const digest = sourceDigest(bytes);
  if (digest !== expected) throw new Error(`${label} has SHA-256 ${digest}, expected ${expected}`);
}

/**
 * Downloads at most `limit` bytes.
 *
 * @param {string} url HTTPS address.
 * @param {number} limit Most bytes to accept.
 * @returns {Promise<Uint8Array>} Response body.
 */
export async function downloadBounded(url, limit) {
  const response = await fetch(url, { signal: AbortSignal.timeout(DOWNLOAD_TIMEOUT_MS) });
  if (!response.ok || !response.body) throw new Error(`${url} answered with status ${response.status}`);
  const chunks = [];
  let received = 0;
  for await (const chunk of response.body) {
    received += chunk.byteLength;
    if (received > limit) throw new Error(`${url} is larger than its pinned ${limit} bytes`);
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

/**
 * Checks a compressed model before and after it is unpacked.
 *
 * @param {SpeechModel} model Pinned model.
 * @param {Uint8Array} download Downloaded gzip file.
 * @returns {Uint8Array} Model bytes.
 */
export function unpackModel(model, download) {
  requireDigest(model.url, download, model.downloadSha256);
  const bytes = gunzipSync(download, { maxOutputLength: model.bytes });
  requireDigest(model.file, bytes, model.sha256);
  return bytes;
}

/**
 * Puts every model that is missing or different into `directory`.
 *
 * @param {string} directory Folder that the builds bundle.
 * @param {readonly SpeechModel[]} models Pinned models.
 * @param {(url: string, limit: number) => Promise<Uint8Array>} download Reads one address.
 * @returns {Promise<string[]>} Names of the files that were downloaded.
 */
export async function ensureSpeechModels(directory, models = SPEECH_MODELS, download = downloadBounded) {
  await mkdir(directory, { recursive: true });
  const downloaded = [];
  for (const model of models) {
    const target = path.join(directory, model.file);
    if (existsSync(target) && sourceDigest(await readFile(target)) === model.sha256) continue;
    const bytes = unpackModel(model, await download(model.url, model.downloadBytes));
    const temporary = path.join(directory, `.${model.file}.${randomUUID()}`);
    try {
      await writeFile(temporary, bytes, { flag: "wx" });
      await rename(temporary, target);
    } finally {
      await rm(temporary, { force: true });
    }
    downloaded.push(model.file);
  }
  return downloaded;
}
