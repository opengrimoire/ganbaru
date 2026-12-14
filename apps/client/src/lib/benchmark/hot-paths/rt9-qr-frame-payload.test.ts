// @vitest-environment jsdom
/**
 * RT9 (`interaction.md`): each QR pairing frame crosses IPC as a JSON array of numbers.
 *
 * Builds a deterministic 1920 by 1080 RGBA camera frame with a QR-like pattern of black and white modules, crops it
 * with the real `pairingFrameCrop` (a 1080 by 1080 square, `MAX_SCAN_SIDE` being 1080), converts it with the real
 * `pairingFrameToLuma`, and sends it through the real `decodePairingQr` to the counting IPC mock. The scanner does
 * this for every frame it reads while the camera is open.
 *
 * Counted unit: the bytes of the JSON body of one `sync_decode_pairing_qr` call, which is what Tauri serializes for
 * an argument object without a raw body. `decodePairingQr` turns the luma bytes into a number array with
 * `Array.from`, so each pixel takes its digits plus a comma: 2 bytes for a dark pixel (`0,`) and 4 for a light one
 * (`255,`), about 3.36 bytes per pixel for this pattern, about a third of it dark. At the pin one frame is 3,914,533
 * bytes against 1,166,400 raw luma bytes. "Done when" (payload bytes drop by at least 4 times) expects at most
 * 978,633 bytes; sending raw bytes alone gives 3.36 times, so the fix also needs a downscale before sending. The decode on the blocking pool is Rust and not measured here.
 */
import { afterEach, describe, expect, it } from "vitest";
import { installCountingIpc, type CountingIpc } from "$lib/benchmark/bench-kit/ipc";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { decodePairingQr } from "$lib/api/sync-devices";
import { pairingFrameCrop, pairingFrameToLuma } from "$lib/vault/pairing-camera";

const CAMERA_WIDTH = 1920;
const CAMERA_HEIGHT = 1080;
/** Pixels per QR module, so a 1080 square holds a 45 by 45 module grid. */
const MODULE_SIZE = 24;
/** Decoded invitation the mock answers with. */
const INVITATION = "ganbaru-pairing:bench";

/** A square RGBA frame of black and white modules, chosen by a fixed hash of the module position. */
function qrLikeFrame(side: number): Uint8ClampedArray {
  const rgba = new Uint8ClampedArray(side * side * 4);
  for (let y = 0; y < side; y += 1) {
    for (let x = 0; x < side; x += 1) {
      const moduleX = Math.floor(x / MODULE_SIZE);
      const moduleY = Math.floor(y / MODULE_SIZE);
      const dark = ((moduleX * 73 + moduleY * 151) ^ (moduleX * moduleY)) % 3 === 0;
      const value = dark ? 0 : 255;
      const offset = (y * side + x) * 4;
      rgba[offset] = value;
      rgba[offset + 1] = value;
      rgba[offset + 2] = value;
      rgba[offset + 3] = 255;
    }
  }
  return rgba;
}

describe("RT9 QR pairing frame payload", () => {
  let ipc: CountingIpc | null = null;

  afterEach(() => {
    ipc?.dispose();
    ipc = null;
  });

  it("sends each frame as a JSON number array", async () => {
    ipc = installCountingIpc({ sync_decode_pairing_qr: () => INVITATION });
    const crop = pairingFrameCrop(CAMERA_WIDTH, CAMERA_HEIGHT);
    const rgba = qrLikeFrame(crop.outputSize);
    const luma = pairingFrameToLuma(rgba);

    expect(await decodePairingQr(crop.outputSize, crop.outputSize, luma)).toBe(INVITATION);
    const [call] = ipc.log();
    const payloadBytes = JSON.stringify(call?.args).length;
    const rawBytes = luma.byteLength;
    reportCount("RT9 QR frame payload", {
      side: crop.outputSize,
      rawBytes,
      payloadBytes,
      bytesPerPixel: (payloadBytes / rawBytes).toFixed(2),
    });

    expect(ipc.calls("sync_decode_pairing_qr")).toBe(1);
    expect(ipc.unhandled()).toEqual([]);
    expect(rawBytes).toBe(1_166_400);
    expect(payloadBytes).toBe(3_914_533);

    const timing = await medianTime("RT9 frame to IPC", async () => {
      await decodePairingQr(crop.outputSize, crop.outputSize, pairingFrameToLuma(rgba));
      JSON.stringify(ipc?.log().at(-1)?.args);
    }, { runs: 5, warmup: 1 });
    reportTiming(timing, { payloadBytes });
  });
});
