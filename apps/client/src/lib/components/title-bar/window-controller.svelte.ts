import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

type CurrentWindow = ReturnType<typeof getCurrentWindow>;

/** What native code decides for a close request of the desktop shell: this window closes alone, or the app quits. */
type NativeCloseVerdict = "dismiss" | "quit";

export interface TitleBarWindowControllerContext {
  window: CurrentWindow;
  /** Count the other app windows on screen, so closing the last one with an app control asks to quit the app instead. */
  otherOpenWindows: () => Promise<number>;
  /** Remember this window's tabs in the shared reopen history and stop saving them, right before it goes. */
  releaseWindow: () => void;
  /** Take this window off the screen: the host window hides so its app-wide work keeps running, others close. */
  dismissWindow: () => Promise<void>;
  benchmarkLocked: () => boolean;
  resetConfirmationOpen: () => boolean;
  requestCloseConfirmation: () => void;
  closeConfirmation: () => void;
  ensureBenchmarkOverlay: () => Promise<void>;
  beforeClose: () => Promise<void>;
  themeEditOpen: () => boolean;
  cancelThemeEdit: () => Promise<void>;
  reportError: (message: string, error: unknown) => void;
}

/** Own native title-bar window observation and close coordination. */
export function createTitleBarWindowController(
  context: TitleBarWindowControllerContext,
) {
  let isMaximized = $state(false);
  /** The answer in flight to a close request of the desktop shell, so a repeated request does not start a second one. */
  let nativeClose: Promise<void> | null = null;

  async function benchmarkBlocksClose(): Promise<boolean> {
    if (context.benchmarkLocked()) return true;
    try {
      return (await invoke<string | null>("read_benchmark_state")) !== null;
    } catch {
      return false;
    }
  }

  async function otherWindowsOpen(): Promise<boolean> {
    try {
      return (await context.otherOpenWindows()) > 0;
    } catch (error) {
      context.reportError("Failed to list open windows:", error);
      return false;
    }
  }

  /** Close this window while others stay open, saving its pending edits first. */
  async function closeWindow(): Promise<void> {
    try {
      await context.beforeClose();
    } catch (error) {
      context.reportError("Failed to save pending edits before closing:", error);
      return;
    }
    context.releaseWindow();
    await context.dismissWindow();
  }

  /** Close this window, or ask to quit the app when it is the last one open. */
  async function requestClose(): Promise<void> {
    if (await otherWindowsOpen()) {
      await closeWindow();
      return;
    }
    if (context.resetConfirmationOpen()) return;
    if (await benchmarkBlocksClose()) {
      void context.ensureBenchmarkOverlay();
      return;
    }
    if (context.resetConfirmationOpen()) return;
    context.requestCloseConfirmation();
  }

  /** Quit the app after this window saved its pending edits. */
  function quit(): void {
    context.closeConfirmation();
    if (context.themeEditOpen()) void context.cancelThemeEdit();
    void invoke("force_quit");
  }

  async function confirmClose(): Promise<void> {
    if (context.benchmarkLocked()) {
      context.closeConfirmation();
      void context.ensureBenchmarkOverlay();
      return;
    }
    try {
      await context.beforeClose();
    } catch (error) {
      context.reportError("Failed to save pending edits before closing:", error);
      return;
    }
    quit();
  }

  /** Whether this window keeps itself open against a close request of the desktop shell. */
  async function refusesNativeClose(): Promise<boolean> {
    if (context.resetConfirmationOpen()) return true;
    if (await benchmarkBlocksClose()) {
      void context.ensureBenchmarkOverlay();
      return true;
    }
    return context.resetConfirmationOpen();
  }

  async function settleNativeClose(): Promise<void> {
    try {
      if (await refusesNativeClose()) {
        await invoke("decline_close_request");
        return;
      }
      try {
        await context.beforeClose();
      } catch (error) {
        await invoke("decline_close_request");
        context.reportError("Failed to save pending edits before closing:", error);
        return;
      }
      const verdict = await invoke<NativeCloseVerdict | null>("complete_close_request");
      if (verdict === "quit") {
        quit();
      } else if (verdict === "dismiss") {
        context.releaseWindow();
        await context.dismissWindow();
      }
    } catch (error) {
      context.reportError("Failed to answer the close request of the desktop shell:", error);
    }
  }

  /**
   * Answer a close request of the desktop shell, such as Quit in a dock or Alt+F4, without the quit dialog: the
   * request already says what the person wants. Native code hears first that this page answers, because it closes
   * a window whose page stays silent. It then decides between closing this window and quitting the app, since a
   * dock asks every window at once.
   */
  function answerNativeClose(): void {
    void invoke("acknowledge_close_request").catch((error: unknown) => {
      context.reportError("Failed to acknowledge the close request of the desktop shell:", error);
    });
    if (nativeClose) return;
    const settling = settleNativeClose().finally(() => {
      if (nativeClose === settling) nativeClose = null;
    });
    nativeClose = settling;
  }

  $effect(() => {
    void context.window.isMaximized().then((value) => { isMaximized = value; });
    let cleanupResize: (() => void) | undefined;
    let cleanupClose: (() => void) | undefined;
    void context.window.onResized(() => {
      void context.window.isMaximized().then((value) => { isMaximized = value; });
    }).then((unlisten) => { cleanupResize = unlisten; });
    void context.window.onCloseRequested((event) => {
      event.preventDefault();
      answerNativeClose();
    }).then((unlisten) => { cleanupClose = unlisten; });
    return () => {
      cleanupResize?.();
      cleanupClose?.();
    };
  });

  return {
    get isMaximized(): boolean { return isMaximized; },
    requestClose,
    confirmClose,
  };
}
