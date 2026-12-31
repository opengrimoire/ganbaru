import { describe, expect, it, vi } from "vitest";
import { createDictationAudioQueue, DICTATION_MAX_PUSH_BYTES, pcmFromSamples } from "./audio";

function gate() {
  let open: () => void = () => undefined;
  const promise = new Promise<void>((resolve) => { open = resolve; });
  return { promise, open };
}

describe("dictation audio", () => {
  it("converts samples to little-endian 16-bit audio and clamps loud ones", () => {
    const view = new DataView(pcmFromSamples(new Float32Array([0, 1, -1, 2, 0.5])).buffer);
    expect([0, 1, 2, 3, 4].map((index) => view.getInt16(index * 2, true))).toEqual([0, 32_767, -32_767, 32_767, 16_384]);
  });

  it("sends in order, one message at a time, and joins the audio that waits", async () => {
    const first = gate();
    const sent: number[][] = [];
    const queue = createDictationAudioQueue(async (audio) => {
      sent.push([...audio]);
      if (sent.length === 1) await first.promise;
    }, () => undefined);
    queue.push(new Uint8Array([1, 2]));
    queue.push(new Uint8Array([3, 4]));
    queue.push(new Uint8Array([5, 6]));
    expect(sent).toEqual([[1, 2]]);
    first.open();
    await queue.drain();
    expect(sent).toEqual([[1, 2], [3, 4, 5, 6]]);
  });

  it("splits audio that is too long for one message without losing a byte", async () => {
    const sizes: number[] = [];
    let last = 0;
    const queue = createDictationAudioQueue(async (audio) => {
      sizes.push(audio.length);
      last = audio.at(-1) ?? 0;
    }, () => undefined);
    const audio = new Uint8Array(DICTATION_MAX_PUSH_BYTES * 2 + 10);
    audio[audio.length - 1] = 7;
    queue.push(audio);
    await queue.drain();
    expect(sizes).toEqual([DICTATION_MAX_PUSH_BYTES, DICTATION_MAX_PUSH_BYTES, 10]);
    expect(last).toBe(7);
  });

  it("reports the first failure once and drops the audio after it", async () => {
    const onFailed = vi.fn();
    const send = vi.fn(async () => { throw new Error("gone"); });
    const queue = createDictationAudioQueue(send, onFailed);
    queue.push(new Uint8Array([1, 2]));
    await vi.waitFor(() => expect(onFailed).toHaveBeenCalledOnce());
    queue.push(new Uint8Array([3, 4]));
    expect(send).toHaveBeenCalledOnce();
  });

  it("gives a failure to the caller that waits for the last audio", async () => {
    const onFailed = vi.fn();
    const blocked = gate();
    const queue = createDictationAudioQueue(async () => {
      await blocked.promise;
      throw new Error("gone");
    }, onFailed);
    queue.push(new Uint8Array([1, 2]));
    const drained = queue.drain();
    blocked.open();
    await expect(drained).rejects.toThrow("gone");
    expect(onFailed).not.toHaveBeenCalled();
  });
});
