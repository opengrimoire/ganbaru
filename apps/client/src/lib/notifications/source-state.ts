/**
 * The lifecycle of one list the notifications panel reads by command. Every move goes through `transition`, and the
 * token of the read in flight stays inside the loading state, so a result from before a vault change never lands.
 */
export type SourceState<T> =
  | { phase: "idle" }
  /** `value` is the last list, still shown. `again` asks for another read because something changed meanwhile. */
  | { phase: "loading"; token: number; value: T | null; again: boolean }
  | { phase: "ready"; value: T }
  | { phase: "failed"; value: T | null };

export type SourceEvent<T> =
  | { type: "start"; token: number }
  | { type: "loaded"; token: number; value: T }
  | { type: "failed"; token: number }
  /** A list another reader of the same command read; a read in flight still lands after it. */
  | { type: "observed"; value: T }
  | { type: "reset" };

/** The list a source shows now, or null before the first one loads. */
export function sourceValue<T>(state: SourceState<T>): T | null {
  return state.phase === "idle" ? null : state.value;
}

/** The only writer of a source state. An event for another read leaves the state unchanged. */
export function transition<T>(state: SourceState<T>, event: SourceEvent<T>): SourceState<T> {
  switch (event.type) {
    case "start":
      if (state.phase === "loading") return state.again ? state : { ...state, again: true };
      return { phase: "loading", token: event.token, value: sourceValue(state), again: false };
    case "loaded":
      return state.phase === "loading" && state.token === event.token ? { phase: "ready", value: event.value } : state;
    case "failed":
      return state.phase === "loading" && state.token === event.token ? { phase: "failed", value: state.value } : state;
    case "observed":
      return state.phase === "loading" ? { ...state, value: event.value } : { phase: "ready", value: event.value };
    case "reset":
      return { phase: "idle" };
  }
}
