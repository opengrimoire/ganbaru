/** Samples per second the recognizer takes. */
export const DICTATION_SAMPLE_RATE = 16_000;
/** The recognizer takes 16-bit mono samples. */
export const DICTATION_BYTES_PER_SECOND = DICTATION_SAMPLE_RATE * 2;
/** Most audio one message to the native side carries, below its limit of ten seconds. */
export const DICTATION_MAX_PUSH_BYTES = DICTATION_BYTES_PER_SECOND * 5;

/** Converts samples between -1 and 1 to signed 16-bit little-endian audio. */
export function pcmFromSamples(samples: Float32Array): Uint8Array {
  const bytes = new Uint8Array(samples.length * 2);
  const view = new DataView(bytes.buffer);
  samples.forEach((sample, index) => {
    const clamped = Math.max(-1, Math.min(1, sample));
    view.setInt16(index * 2, Math.round(clamped * 32_767), true);
  });
  return bytes;
}

/** Sends audio in order, one message at a time, and joins the audio that arrives meanwhile. */
export interface DictationAudioQueue {
  push(audio: Uint8Array): void;
  /** Resolves when all audio is sent. Rejects when sending failed; audio after a failure is dropped. */
  drain(): Promise<void>;
}

/**
 * Creates a queue in front of `send`, which resolves when the recognizer has room for more.
 *
 * @param onFailed Hears about the first failure, unless `drain` already waits for it.
 */
export function createDictationAudioQueue(
  send: (audio: Uint8Array) => Promise<void>,
  onFailed: (error: unknown) => void,
): DictationAudioQueue {
  let chunks: Uint8Array[] = [];
  let sending: Promise<void> | null = null;
  let failed = false;
  let draining = false;

  /** Takes the audio of the next message out of the queue. */
  function take(): Uint8Array {
    const taken: Uint8Array[] = [];
    let length = 0;
    while (chunks[0] !== undefined && length < DICTATION_MAX_PUSH_BYTES) {
      const room = DICTATION_MAX_PUSH_BYTES - length;
      const chunk = chunks[0];
      if (chunk.length <= room) chunks.shift();
      else chunks[0] = chunk.subarray(room);
      const part = chunk.subarray(0, room);
      taken.push(part);
      length += part.length;
    }
    const joined = new Uint8Array(length);
    let offset = 0;
    for (const part of taken) {
      joined.set(part, offset);
      offset += part.length;
    }
    return joined;
  }

  async function sendAll(): Promise<void> {
    try {
      while (chunks.length > 0) await send(take());
    } catch (error: unknown) {
      failed = true;
      chunks = [];
      if (!draining) onFailed(error);
      throw error;
    } finally {
      sending = null;
    }
  }

  return {
    push(audio) {
      if (failed || audio.length === 0) return;
      chunks.push(audio);
      if (sending !== null) return;
      sending = sendAll();
      // `drain` and `onFailed` report the failure.
      sending.catch(() => undefined);
    },
    async drain() {
      draining = true;
      await sending;
    },
  };
}
