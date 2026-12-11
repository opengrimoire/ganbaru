export type MobileBackAction =
  | "consume-feature-layer"
  | "close-nested-route"
  | "activate-first-tab"
  | "show-calendar"
  | "release-to-system";

/** The phone's two sections: the Calendar, where Back leaves the app, and the Projects tab workspace. */
export type MobileSection = "calendar" | "projects";

export interface MobileBackState {
  featureLayerOpen: boolean;
  nestedRouteOpen: boolean;
  /** Whether the first workspace tab is active, which Back returns to before leaving the Projects section. */
  firstTabActive: boolean;
  section: MobileSection;
}

export interface MobileBackListener {
  unregister(): Promise<void>;
}

export type MobileBackListenerFactory = (
  handler: () => void,
) => Promise<MobileBackListener>;

/**
 * Keep Tauri's Android Back listener installed only while the app can consume Back.
 *
 * Tauri delegates to Android only when no JavaScript listener exists, so the true
 * app root must release the listener instead of trying to return a value from it.
 */
export class MobileBackListenerController {
  readonly #factory: MobileBackListenerFactory;
  readonly #handler: () => void;
  readonly #onError: (error: unknown) => void;
  #desired = false;
  #disposed = false;
  #listener: MobileBackListener | null = null;
  #operation: Promise<void> = Promise.resolve();

  constructor(
    factory: MobileBackListenerFactory,
    handler: () => void,
    onError: (error: unknown) => void,
  ) {
    this.#factory = factory;
    this.#handler = handler;
    this.#onError = onError;
  }

  /** Reconcile whether the app should intercept Android Back. */
  setEnabled(enabled: boolean): Promise<void> {
    if (this.#disposed) return this.#operation;
    this.#desired = enabled;
    return this.#enqueueReconcile();
  }

  /** Release the native listener and ignore future state changes. */
  dispose(): Promise<void> {
    this.#disposed = true;
    this.#desired = false;
    return this.#enqueueReconcile();
  }

  #enqueueReconcile(): Promise<void> {
    this.#operation = this.#operation
      .then(() => this.#reconcile())
      .catch((error: unknown) => {
        this.#onError(error);
      });
    return this.#operation;
  }

  async #reconcile(): Promise<void> {
    const shouldListen = this.#desired && !this.#disposed;
    if (shouldListen && !this.#listener) {
      const listener = await this.#factory(this.#handler);
      if (this.#desired && !this.#disposed) {
        this.#listener = listener;
      } else {
        await listener.unregister();
      }
      return;
    }

    if (!shouldListen && this.#listener) {
      const listener = this.#listener;
      this.#listener = null;
      await listener.unregister();
    }
  }
}

/**
 * Choose one deterministic action for an Android system-back press. Inside the Projects section Back unwinds nested
 * routes and returns to the first tab before showing the Calendar; the Calendar section releases Back to Android.
 */
export function resolveMobileBackAction(state: MobileBackState): MobileBackAction {
  if (state.featureLayerOpen) return "consume-feature-layer";
  if (state.section === "calendar") return "release-to-system";
  if (state.nestedRouteOpen) return "close-nested-route";
  if (!state.firstTabActive) return "activate-first-tab";
  return "show-calendar";
}
