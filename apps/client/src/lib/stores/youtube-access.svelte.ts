import { youtubeAccessView, type YouTubeAccessView } from "$lib/distractions/extension-install";
import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";

/** How often a screen that shows the switch in the browser looks again, so it follows soon after the click. */
const POLL_MS = 2_000;

/** Whether the browser extension may play YouTube, kept current while a screen that shows it is open. */
export interface YouTubeAccessWatch {
  /** What the last known status shows, from the first frame on when the app already read one. */
  readonly view: YouTubeAccessView;
  /** Whether this watch has read the status itself, for screens that act on the answer instead of showing it. */
  readonly checked: boolean;
  /** Reads the status again and returns what it shows now. */
  refresh(): Promise<YouTubeAccessView>;
  /** Watches until the returned function runs. Coming back to the window looks again at once. */
  start(): () => void;
}

/** Creates a watch over the extension status that the whole app shares. */
export function createYouTubeAccessWatch(): YouTubeAccessWatch {
  const connection = getDistractionsExtensionConnection();
  let checked = $state(false);

  function currentView(): YouTubeAccessView {
    return youtubeAccessView(connection.status, connection.error !== null);
  }

  async function refresh(): Promise<YouTubeAccessView> {
    await connection.refresh();
    checked = true;
    return currentView();
  }

  return {
    get view() {
      return currentView();
    },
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
