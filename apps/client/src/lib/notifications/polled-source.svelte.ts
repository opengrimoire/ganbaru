import { sourceValue, transition, type SourceEvent, type SourceState } from "./source-state";

/**
 * Runs the reads of one list and keeps the latest. Refreshes asked for while one runs become one more read. A list is
 * never null, because null means that nothing loaded yet.
 */
export class PolledSource<T extends NonNullable<unknown>> {
  private state = $state.raw<SourceState<T>>({ phase: "idle" });
  private nextToken = 1;

  /**
   * @param label Names the list in a warning when its read fails.
   * @param read Reads the list.
   */
  constructor(
    private readonly label: string,
    private readonly read: () => Promise<T>,
  ) {}

  /** The latest list, or null before the first one loads. */
  get value(): T | null {
    return sourceValue(this.state);
  }

  get phase(): SourceState<T>["phase"] {
    return this.state.phase;
  }

  /** Reads the list again. */
  async refresh(): Promise<void> {
    const token = this.nextToken++;
    this.apply({ type: "start", token });
    if (!this.reading(token)) return;
    let result: SourceEvent<T>;
    try {
      result = { type: "loaded", token, value: await this.read() };
    } catch (cause: unknown) {
      console.warn(`[notifications] ${this.label} could not be read`, cause);
      result = { type: "failed", token };
    }
    const settling = this.state;
    if (!this.reading(token)) return;
    this.apply(result);
    if (settling.phase === "loading" && settling.again) await this.refresh();
  }

  /** Shows a list another reader of the same command read, without reading again. */
  observe(value: T): void {
    this.apply({ type: "observed", value });
  }

  /** Forgets the list, so a read still running never lands. */
  reset(): void {
    this.apply({ type: "reset" });
  }

  private reading(token: number): boolean {
    return this.state.phase === "loading" && this.state.token === token;
  }

  private apply(event: SourceEvent<T>): void {
    this.state = transition(this.state, event);
  }
}
