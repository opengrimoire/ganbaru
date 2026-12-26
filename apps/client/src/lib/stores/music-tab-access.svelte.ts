import type { MusicTabService } from "$lib/api/music";
import { musicTabAccessView, type MusicTabAccessView } from "$lib/distractions/extension-install";
import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";

/** How often a screen that shows the switch in the browser looks again, so it follows soon after the click. */
const POLL_MS = 2_000;

/** Whether the browser extension may play the music services, kept current while a screen that shows it is open. */
export interface MusicTabAccessWatch {
  /** What the last known status shows for a service, from the first frame on when the app already read one. */
  view(service: MusicTabService): MusicTabAccessView;
  /** Whether this watch has read the status itself, for screens that act on the answer instead of showing it. */
  readonly checked: boolean;
  /** Reads the status again. */
  refresh(): Promise<void>;
  /** Watches until the returned function runs. Coming back to the window looks again at once. */
  start(): () => void;
}

/** Creates a watch over the extension status that the whole app shares. */
export function createMusicTabAccessWatch(): MusicTabAccessWatch {
  const connection = getDistractionsExtensionConnection();
  let checked = $state(false);

  async function refresh(): Promise<void> {
    await connection.refresh();
    checked = true;
  }

  return {
    view: (service) => musicTabAccessView(service, connection.status, connection.error !== null),
    get checked() {
      return checked;
    },
    refresh,
    start() {
      const lookAgain = () => {
        if (document.visibilityState === "visible") void refresh();
      };
      void refresh();
      const timer = window.setInterval(lookAgain, POLL_MS);
      window.addEventListener("focus", lookAgain);
      document.addEventListener("visibilitychange", lookAgain);
      return () => {
        window.clearInterval(timer);
        window.removeEventListener("focus", lookAgain);
        document.removeEventListener("visibilitychange", lookAgain);
      };
    },
  };
}
