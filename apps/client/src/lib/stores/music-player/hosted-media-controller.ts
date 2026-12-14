import { retainHostedMedia } from "$lib/api/music";

interface MusicHostedMediaControllerOptions {
  /** The hosted URLs the presentation shows or plays at this moment. */
  currentUrls(): string[];
  retain?: typeof retainHostedMedia;
  /** First generation of this page. It has to be newer than those of an earlier page of the same window. */
  firstGeneration?: number;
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
  /** Releases hosted media the presentation stopped using. */
  syncRetention(): void;
}

/** Keeps the media the loopback host serves in step with what the player presents. */
export function createMusicHostedMediaController(
  options: MusicHostedMediaControllerOptions,
): MusicHostedMediaController {
  const retain = options.retain ?? retainHostedMedia;
  const pendingGenerations = new Set<number>();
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
      await retain(options.currentUrls(), releasableGeneration());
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

  return { host, syncRetention };
}
