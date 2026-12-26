// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { NativeMusicCommand, NativeMusicIntent, NativeMusicSnapshot } from "$lib/music/session/native-session";

const mocks = vi.hoisted(() => ({ command: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  Channel: class { constructor(public onmessage: (value: unknown) => void) {} },
  invoke: vi.fn(async () => null),
  isTauri: () => false,
}));
vi.mock("$lib/api/music-session", () => {
  const settled = async () => undefined;
  return {
    musicSessionCommand: mocks.command, musicSessionStart: settled, musicSessionObserve: settled, musicSessionHost: settled,
    musicSessionSubscribe: settled, musicSessionAcknowledge: settled, musicSessionUnsubscribe: settled, musicSessionReadFrame: settled,
  };
});

/** A session that answers one command per `settle` call, as the native side does when each change is saved. */
class SlowSession {
  readonly intents: NativeMusicIntent[] = [];
  private readonly replies: { resolve: (value: NativeMusicSnapshot) => void; reject: (error: unknown) => void }[] = [];
  private revision = 1;
  private volume = 0.5;

  constructor(private muted: boolean) {}

  command = (command: NativeMusicCommand): Promise<NativeMusicSnapshot> => {
    if (command.intent.kind === "online") return Promise.resolve(this.snapshot());
    this.intents.push(command.intent);
    return new Promise((resolve, reject) => this.replies.push({ resolve, reject }));
  };

  async settle(): Promise<void> {
    await vi.waitFor(() => expect(this.replies).toHaveLength(1));
    const intent = this.intents.at(-1);
    if (intent?.kind === "volume") this.volume = intent.volume;
    if (intent?.kind === "muted") this.muted = intent.muted;
    this.replies.shift()?.resolve(this.snapshot());
    await new Promise((done) => setTimeout(done, 0));
  }

  async refuse(): Promise<void> {
    await vi.waitFor(() => expect(this.replies).toHaveLength(1));
    this.replies.shift()?.reject({ code: "validation", message: "refused" });
    await new Promise((done) => setTimeout(done, 0));
  }

  get waiting(): number { return this.replies.length; }

  private snapshot(): NativeMusicSnapshot {
    return { soundscapeVersion: null, sessionId: "session", revision: ++this.revision, generation: 1, queueRevision: 1, currentIndex: null,
      currentSource: null, backend: "browser", status: "idle", positionMs: 0, durationMs: null, volume: this.volume, muted: this.muted,
      rate: 1, order: "in-order", repeatMode: "off", owner: "manual", context: null, playlistId: null, queueName: "",
      ad: false, tabPlayers: { youtube: "waiting", spotify: "waiting" }, canPrevious: false, canNext: false, issue: null, error: null, reviewCheckpointId: null, queue: [] };
  }
}

async function connectedPlayer(muted = false) {
  const session = new SlowSession(muted);
  mocks.command.mockImplementation(session.command);
  const { getMusicPlayer } = await import("./music-player.svelte");
  const player = getMusicPlayer();
  player.init();
  await vi.waitFor(() => expect(player.snapshot.volume).toBe(0.5));
  return { player, session };
}

describe("Music volume", () => {
  beforeEach(() => { vi.resetModules(); mocks.command.mockReset(); });

  afterEach(async () => {
    const { getMusicPlayer } = await import("./music-player.svelte");
    getMusicPlayer().destroy();
    vi.restoreAllMocks();
  });

  it("shows every step of a held key at once and sends only the first and the last", async () => {
    const { player, session } = await connectedPlayer();
    const steps = Array.from({ length: 6 }, () => player.adjustVolume(0.05));
    expect(player.volumeControlValue).toBeCloseTo(0.8);

    await session.settle();
    expect(player.volumeControlValue).toBeCloseTo(0.8);
    await session.settle();
    await Promise.all(steps);

    expect(session.waiting).toBe(0);
    expect(session.intents).toEqual([
      { kind: "volume", volume: expect.closeTo(0.55) },
      { kind: "volume", volume: expect.closeTo(0.8) },
    ]);
    expect(player.snapshot.volume).toBeCloseTo(0.8);
  });

  it("unmutes when the volume changes while muted", async () => {
    const { player, session } = await connectedPlayer(true);
    const change = player.setVolume(0.7);
    await session.settle();
    await session.settle();
    await change;
    expect(session.intents).toEqual([{ kind: "volume", volume: 0.7 }, { kind: "muted", muted: false }]);
    expect(player.muted).toBe(false);
  });

  it("keeps a mute that follows a volume change still on its way", async () => {
    const { player, session } = await connectedPlayer();
    const changes = [player.adjustVolume(0.05), player.adjustVolume(0.05), player.toggleMute()];
    await session.settle();
    await session.settle();
    await session.settle();
    await Promise.all(changes);
    expect(session.waiting).toBe(0);
    expect(player.muted).toBe(true);
    expect(player.volumeControlValue).toBeCloseTo(0.6);
  });

  it("sends the newest volume after the one before it is refused", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const { player, session } = await connectedPlayer();
    const changes = [player.setVolume(0.6), player.setVolume(0.9)];
    await session.refuse();
    expect(player.volumeControlValue).toBe(0.9);
    await session.settle();
    await Promise.all(changes);
    expect(session.intents).toEqual([{ kind: "volume", volume: 0.6 }, { kind: "volume", volume: 0.9 }]);
    expect(player.snapshot.volume).toBe(0.9);
  });

  it("drops a waiting volume when the vault changes", async () => {
    const { setActiveVaultIdentity } = await import("$lib/vault/active-vault");
    setActiveVaultIdentity("first");
    const { player, session } = await connectedPlayer();
    const changes = [player.setVolume(0.6), player.setVolume(0.9)];
    await vi.waitFor(() => expect(session.waiting).toBe(1));
    setActiveVaultIdentity("second");
    await session.settle();
    await Promise.all(changes);
    expect(session.intents).toEqual([{ kind: "volume", volume: 0.6 }]);
    expect(player.playerError).toBeNull();
  });

  it("shows the chosen volume instead of zero while its unmute is on the way", async () => {
    const { player, session } = await connectedPlayer(true);
    expect(player.volumeFeedbackLabel).toContain("0%");
    const change = player.setVolume(0.7);
    expect(player.volumeFeedbackLabel).toContain("70%");
    await session.settle();
    await session.settle();
    await change;
    expect(player.volumeFeedbackLabel).toContain("70%");
  });

  it("returns to the session volume and reports the problem when a change is refused", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const { player, session } = await connectedPlayer();
    const change = player.setVolume(0.9);
    expect(player.volumeControlValue).toBe(0.9);
    await session.refuse();
    await change;
    expect(player.volumeControlValue).toBe(0.5);
    expect(player.playerError).not.toBeNull();
  });
});
