import { retainHostedMedia } from "$lib/api/music";

interface MusicHostedMediaControllerOptions {
  /** The hosted URLs the presentation shows or plays at this moment. */
  currentUrls(): string[];
  retain?: typeof retainHostedMedia;
  /** First generation of this page. It has to be newer than those of an earlier page of the same window. */
  firstGeneration?: number;
}

/** Media that stays hosted, whatever the presentation shows, until it is released. */
export interface HeldMusicMedia {
  url: string;
  release(): void;
}

export interface MusicHostedMediaController {
  /**
   * Registers media and hands the result to the presentation. The media stays hosted from the request until `adopt`
   * returns, whatever else releases media meanwhile; afterwards only `currentUrls` keeps it.
   */
  host<Result>(
    register: (generation: number) => Promise<Result>,
    adopt: (result: Result) => void,
  ): Promise<void>;
  /** Registers media for a use beside the presentation. */
  hold(register: (generation: number) => Promise<string>): Promise<HeldMusicMedia>;
  /** Releases hosted media the presentation stopped using. */
  syncRetention(): void;
}

/** Keeps the media the loopback host serves in step with what the player presents. */
export function createMusicHostedMediaController(
  options: MusicHostedMediaControllerOptions,
): MusicHostedMediaController {
  const retain = options.retain ?? retainHostedMedia;
  const pendingGenerations = new Set<number>();
  const heldMedia = new Set<HeldMusicMedia>();
  let generation = options.firstGeneration ?? Date.now();
  let retention: Promise<void> = Promise.resolve();
  let isRetentionQueued = false;

  /** The newest generation whose unused media can go without touching a registration in flight. */
  function releasableGeneration(): number {
    return pendingGenerations.size === 0 ? generation : Math.min(...pendingGenerations) - 1;
  }

  function syncRetention(): void {
    if (isRetentionQueued) return;
    isRetentionQueued = true;
    retention = retention.then(async () => {
      isRetentionQueued = false;
      const heldUrls = [...heldMedia].map((media) => media.url);
      await retain([...new Set([...options.currentUrls(), ...heldUrls])], releasableGeneration());
    }).catch((error: unknown) => {
      console.error("Unable to release unused Music media.", error);
    });
  }

  async function host<Result>(
    register: (generation: number) => Promise<Result>,
    adopt: (result: Result) => void,
  ): Promise<void> {
    generation += 1;
    const hosted = generation;
    pendingGenerations.add(hosted);
    try {
      adopt(await register(hosted));
    } finally {
      pendingGenerations.delete(hosted);
      syncRetention();
    }
  }

  async function hold(register: (generation: number) => Promise<string>): Promise<HeldMusicMedia> {
    const media: HeldMusicMedia = {
      url: "",
      release: () => {
        if (heldMedia.delete(media)) syncRetention();
      },
    };
    await host(register, (url) => {
      media.url = url;
      heldMedia.add(media);
    });
    return media;
  }

  return { host, hold, syncRetention };
}
