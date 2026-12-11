import type { Snippet } from "svelte";
import { untrack } from "svelte";

interface RegisteredLeading {
  id: symbol;
  snippet: Snippet;
}

let leadings = $state.raw<RegisteredLeading[]>([]);

/**
 * The control at the start of the phone's top bar, which the open workspace view supplies, such as the Projects,
 * Notes, or Chat context switcher. The view mounted last wins while several are mounted.
 */
export interface MobileTopBarLeading {
  /** The control to draw, or null when no open view supplies one. */
  readonly current: Snippet | null;
  /** Supplies `snippet` from an effect while the view shows; the returned function takes it back. */
  provide(snippet: Snippet): () => void;
}

export function getMobileTopBarLeading(): MobileTopBarLeading {
  return {
    get current(): Snippet | null {
      return leadings.at(-1)?.snippet ?? null;
    },

    provide(snippet: Snippet): () => void {
      const id = Symbol("mobile-top-bar-leading");
      leadings = [...untrack(() => leadings), { id, snippet }];
      let provided = true;
      return () => {
        if (!provided) return;
        provided = false;
        leadings = untrack(() => leadings).filter((candidate) => candidate.id !== id);
      };
    },
  };
}
