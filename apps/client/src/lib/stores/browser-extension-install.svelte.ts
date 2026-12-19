import { installBrowserExtension, type BrowserExtensionInstall } from "$lib/api/distractions";

/** What the last request to place the browser extension gave. */
type BrowserExtensionInstallRequest =
  | { kind: "preparing" }
  | { kind: "failed"; message: string }
  | { kind: "ready"; install: BrowserExtensionInstall };

let request = $state.raw<BrowserExtensionInstallRequest>({ kind: "preparing" });
let inFlight: Promise<void> | null = null;

async function runPrepare(): Promise<void> {
  try {
    request = { kind: "ready", install: await installBrowserExtension() };
  } catch (error: unknown) {
    request = { kind: "failed", message: error instanceof Error ? error.message : String(error) };
  }
}

/**
 * The browser extension that Ganbaru places for the person to load, shared by every screen with the install steps. The
 * last result stays while a new request runs, so steps that open again show at once.
 */
export function getBrowserExtensionInstall() {
  return {
    get request(): BrowserExtensionInstallRequest {
      return request;
    },
    /** Places the extension and looks for the installed browsers; a failure is kept in `request`, never thrown. */
    prepare(): Promise<void> {
      inFlight ??= runPrepare().finally(() => {
        inFlight = null;
      });
      return inFlight;
    },
  };
}
