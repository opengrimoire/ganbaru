import type { MobileBackLayer, MobileBackStack } from "./mobile-back-stack-contracts";
import { untrack } from "svelte";
import { getWorkspacePaneShown, type WorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";

export type { MobileBackLayer, MobileBackStack } from "./mobile-back-stack-contracts";

interface RegisteredMobileBackLayer extends MobileBackLayer {
  id: symbol;
  shown: WorkspacePaneShown;
}

let layers = $state<RegisteredMobileBackLayer[]>([]);

function topShownLayer(): RegisteredMobileBackLayer | undefined {
  return layers.findLast((layer) => layer.shown());
}

/**
 * Coordinate mobile overlays and nested surfaces as a last-opened-first-closed stack.
 *
 * Callers register from an effect only while their layer is active. Registering
 * at activation time makes array order match visual stacking order. A layer
 * registered from a place the shell keeps mounted while hidden is skipped until
 * that place shows again, so Back never closes something off screen.
 *
 * @param shown Whether layers this caller registers are on screen. Defaults to the
 *   calling view's pane, which requires component initialization; callers outside
 *   a component pass their own.
 */
export function getMobileBackStack(shown: WorkspacePaneShown = getWorkspacePaneShown()): MobileBackStack {
  return {
    get hasActiveLayer(): boolean {
      return topShownLayer() !== undefined;
    },

    activate(layer: MobileBackLayer): () => void {
      const id = Symbol("mobile-back-layer");
      layers = [...untrack(() => layers), { ...layer, id, shown }];
      let registered = true;
      return () => {
        if (!registered) return;
        registered = false;
        layers = untrack(() => layers).filter((candidate) => candidate.id !== id);
      };
    },

    consume(): boolean {
      const layer = topShownLayer();
      if (!layer) return false;
      layer.handle();
      return true;
    },
  };
}
