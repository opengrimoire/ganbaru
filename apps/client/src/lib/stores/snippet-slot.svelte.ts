import type { Snippet } from "svelte";
import { untrack } from "svelte";

interface ProvidedSnippet {
  id: symbol;
  snippet: Snippet;
}

/**
 * A place in the app chrome that another component fills with a control it owns, so the control keeps its owner's
 * state and reactivity while it draws somewhere else. The snippet provided last wins while several are provided.
 */
export interface SnippetSlot {
  /** The control to draw, or null when nothing provides one. */
  readonly current: Snippet | null;
  /** Supplies `snippet` from an effect while its owner shows; the returned function takes it back. */
  provide(snippet: Snippet): () => void;
}

/** Creates an empty slot; keep the result in a module so every reader and provider shares it. */
export function createSnippetSlot(): SnippetSlot {
  let provided = $state.raw<ProvidedSnippet[]>([]);

  return {
    get current(): Snippet | null {
      return provided.at(-1)?.snippet ?? null;
    },

    provide(snippet: Snippet): () => void {
      const id = Symbol("snippet-slot");
      provided = [...untrack(() => provided), { id, snippet }];
      let active = true;
      return () => {
        if (!active) return;
        active = false;
        provided = untrack(() => provided).filter((candidate) => candidate.id !== id);
      };
    },
  };
}
