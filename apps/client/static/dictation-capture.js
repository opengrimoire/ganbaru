/**
 * Hands the microphone samples of a dictation to the page in blocks of about 100 ms. The audio context runs at the
 * sample rate of the recognizer, so the browser already resampled them.
 */
const BLOCK_SAMPLES = 1600;

class DictationCapture extends AudioWorkletProcessor {
  constructor() {
    super();
    this.block = new Float32Array(BLOCK_SAMPLES);
    this.length = 0;
  }

  process(inputs) {
    const channels = inputs[0] ?? [];
    const samples = channels[0];
    if (samples === undefined) return true;
    for (let index = 0; index < samples.length; index += 1) {
      this.block[this.length] = samples[index];
      this.length += 1;
      if (this.length === BLOCK_SAMPLES) {
        this.port.postMessage(this.block.slice());
        this.length = 0;
      }
    }
    return true;
  }
}

registerProcessor("ganbaru-dictation-capture", DictationCapture);
