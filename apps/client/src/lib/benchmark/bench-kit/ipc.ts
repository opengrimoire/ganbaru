/**
 * Counting Tauri IPC mock for frontend count benches.
 *
 * Built on `mockIPC` from `@tauri-apps/api/mocks` with mocked events, so the real `invoke`, `listen`, and `emit`
 * wrappers run. It needs a `window`, so a bench file that installs it starts with `// @vitest-environment jsdom`.
 * Event plugin traffic (`listen`, `emit`, `unlisten`) is handled by the Tauri mock and is never counted.
 */
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";

/** Arguments of one invoke call as the real wrapper sent them. */
export type IpcArgs = Record<string, unknown> | undefined;

/** Answer for one command; may return a value, a promise, or throw to reject the call. */
export type IpcHandler = (args: IpcArgs) => unknown;

/** One invoke call, in call order. */
export interface IpcCall {
  command: string;
  args: IpcArgs;
}

/** A held call that has not been answered yet (hold mode only). */
export interface PendingIpcCall extends IpcCall {
  /** Answer the call through its handler, or reject it when the command has none. */
  release(): void;
}

/** Options for {@link installCountingIpc}. */
export interface CountingIpcOptions {
  /**
   * Hold every call until the bench releases it, to measure how many round trips run in series. Defaults to
   * false, where each call is answered at once.
   */
  hold?: boolean;
}

/** The installed mock. Every read reflects calls made since install or the last {@link CountingIpc.reset}. */
export interface CountingIpc {
  /** Calls of one command, or of every command when none is named. */
  calls(command?: string): number;
  /** Calls per command. */
  counts(): Record<string, number>;
  /** Every call in order. */
  log(): readonly IpcCall[];
  /** Commands called without a handler. Each such call was rejected; a bench asserts this is empty. */
  unhandled(): readonly string[];
  /** Add or replace the handler of one command. */
  handle(command: string, handler: IpcHandler): void;
  /** Calls held and not yet released, oldest first (hold mode only). */
  pending(): readonly PendingIpcCall[];
  /** Release every call held now, then let the resulting microtasks settle. Returns how many were released. */
  releasePending(): Promise<number>;
  /** Emit a Tauri event to every listener registered through the real `listen`. */
  emit(event: string, payload?: unknown): Promise<void>;
  /** Forget counts, the log, and unhandled commands, keeping handlers. */
  reset(): void;
  /** Remove the mock from `window`. */
  dispose(): void;
}

/**
 * Let pending promise callbacks run, including chains several links long.
 *
 * @param rounds Macrotask turns to yield; each turn drains the microtask queue.
 */
export async function settle(rounds = 3): Promise<void> {
  for (let round = 0; round < rounds; round += 1) {
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
  }
}

/**
 * Install the counting IPC mock on `window`.
 *
 * @param handlers Answers per command name. A command without one rejects and is listed by `unhandled()`.
 * @param options Hold mode and other switches.
 * @returns The mock; call `dispose()` in `afterEach`.
 */
export function installCountingIpc(
  handlers: Record<string, IpcHandler> = {},
  options: CountingIpcOptions = {},
): CountingIpc {
  const table = new Map(Object.entries(handlers));
  let log: IpcCall[] = [];
  let unhandled: string[] = [];
  let held: PendingIpcCall[] = [];

  const answer = (command: string, args: IpcArgs): Promise<unknown> => {
    const handler = table.get(command);
    if (!handler) {
      unhandled.push(command);
      return Promise.reject(new Error(`bench IPC has no handler for ${command}`));
    }
    try {
      return Promise.resolve(handler(args));
    } catch (error) {
      return Promise.reject(error);
    }
  };

  mockIPC(
    (command, payload) => {
      const args = payload as IpcArgs;
      log.push({ command, args });
      if (!options.hold) return answer(command, args);
      return new Promise((resolve, reject) => {
        held.push({ command, args, release: () => answer(command, args).then(resolve, reject) });
      });
    },
    { shouldMockEvents: true },
  );

  return {
    calls: (command) => (command === undefined ? log.length : log.filter((call) => call.command === command).length),
    counts: () => {
      const counts: Record<string, number> = {};
      for (const call of log) counts[call.command] = (counts[call.command] ?? 0) + 1;
      return counts;
    },
    log: () => log,
    unhandled: () => unhandled,
    handle: (command, handler) => {
      table.set(command, handler);
    },
    pending: () => held,
    releasePending: async () => {
      const batch = held;
      held = [];
      for (const call of batch) call.release();
      await settle();
      return batch.length;
    },
    emit: async (event, payload) => {
      await emit(event, payload);
      await settle();
    },
    reset: () => {
      log = [];
      unhandled = [];
    },
    dispose: () => {
      held = [];
      clearMocks();
    },
  };
}
