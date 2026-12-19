/**
 * Lets the Android shell run in a phone-sized frame of the desktop probe. The frame uses the
 * window's native bridge, so places show the seeded vault through the commands both platforms
 * share, and only the commands Android alone has are answered here.
 */
import type { IpcArgs, IpcHandler } from "../bench-kit/ipc";

/** The part of Tauri's injected object the bridge replaces; the rest is the window's own. */
interface NativeBridge {
  invoke: (command: string, args?: unknown, options?: unknown) => Promise<unknown>;
}

type BridgedWindow = Window & {
  __TAURI_INTERNALS__?: NativeBridge;
  /** Where Tauri's event API drops a listener. */
  __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown;
};

const rejected = new Map<string, string>();

/** Commands the window refused, with the first reason, which a report shows so no error is mistaken for content. */
export function rejectedCommands(): Record<string, string> {
  return Object.fromEntries(rejected);
}

/**
 * Connects this frame to the native bridge of the page around it.
 *
 * @param handlers Answers of the commands that must not reach the desktop backend.
 * @throws Error when the frame has a bridge of its own, or the page around it has none.
 */
export function connectFrame(handlers: Record<string, IpcHandler>): void {
  const frame = window as BridgedWindow;
  const parent = window.parent as BridgedWindow;
  const bridge = parent.__TAURI_INTERNALS__;
  if (parent === window || !bridge) throw new Error("the probed frame has no native window around it");
  if (frame.__TAURI_INTERNALS__) throw new Error("the probed frame already has a native bridge");
  const invoke: NativeBridge["invoke"] = async (command, args = {}, options) => {
    const handler = handlers[command];
    if (handler) return handler(args as IpcArgs);
    try {
      return await bridge.invoke(command, args, options);
    } catch (error) {
      if (!rejected.has(command)) rejected.set(command, typeof error === "string" ? error : JSON.stringify(error));
      throw error;
    }
  };
  // Defined, not assigned, because the property it hides is read-only.
  frame.__TAURI_INTERNALS__ = Object.create(bridge, { invoke: { value: invoke } }) as NativeBridge;
  frame.__TAURI_EVENT_PLUGIN_INTERNALS__ = parent.__TAURI_EVENT_PLUGIN_INTERNALS__;
}
