import { afterEach, describe, expect, it, vi } from "vitest";
import { openWebMicrophone } from "./web-microphone";

/** The scripts in the static folder of the client, such as `/static/dictation-capture.js`. */
const staticScripts = Object.keys(import.meta.glob("/static/*.js"));

const { loaded, stopped } = vi.hoisted(() => ({ loaded: [] as string[], stopped: vi.fn() }));

class FakeAudioContext {
  destination = {};
  audioWorklet = {
    addModule: async (url: string) => {
      loaded.push(url);
    },
  };
  createMediaStreamSource = () => ({ connect: () => undefined });
  resume = async () => undefined;
  close = async () => undefined;
}

class FakeWorkletNode {
  port = { onmessage: null };
  connect = () => undefined;
}

function stubMicrophone(audioContext: unknown): void {
  const track = { stop: stopped, addEventListener: () => undefined };
  const stream = { getTracks: () => [track], getAudioTracks: () => [track] };
  vi.stubGlobal("navigator", { mediaDevices: { getUserMedia: async () => stream } });
  vi.stubGlobal("AudioContext", audioContext);
  vi.stubGlobal("AudioWorkletNode", FakeWorkletNode);
}

const events = { onAudio: () => undefined, onLevel: () => undefined, onLost: () => undefined };

describe("web microphone", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    loaded.length = 0;
    stopped.mockClear();
  });

  it("loads the capture worklet from a file that the bundler can find", async () => {
    stubMicrophone(FakeAudioContext);
    const close = await openWebMicrophone(events);
    close();
    expect(loaded).toHaveLength(1);
    const { pathname } = new URL(loaded[0] ?? "");
    expect(staticScripts.some((file) => pathname.endsWith(file))).toBe(true);
  });

  it("closes the microphone when its audio cannot be processed", async () => {
    stubMicrophone(
      class extends FakeAudioContext {
        override audioWorklet = { addModule: () => Promise.reject(new Error("no worklet")) };
      },
    );
    await expect(openWebMicrophone(events)).rejects.toMatchObject({ failure: "unavailable" });
    expect(stopped).toHaveBeenCalledOnce();
  });
});
