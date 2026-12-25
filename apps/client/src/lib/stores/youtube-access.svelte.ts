import { youtubeAccessView, type YouTubeAccessView } from "$lib/distractions/extension-install";
import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";

/** How often a screen that waits for the switch in the browser looks again, so it moves on soon after the click. */
const WAITING_POLL_MS = 2_000;

/** Whether the browser extension may play YouTube, kept current while a screen that asks for it is open. */
export interface YouTubeAccessWatch {
  readonly view: YouTubeAccessView;
  /** Reads the status again and returns what it shows now. */
  refresh(): Promise<YouTubeAccessView>;
  /** Watches until the returned function runs. Coming back to the window looks again at once. */
  start(): () => void;
}

/** Creates a watch that stays at `checking` until its own first read ends, so a stale answer never shows. */
export function createYouTubeAccessWatch(): YouTubeAccessWatch {
  const connection = getDistractionsExtensionConnection();
  let checked = $state(false);

  function currentView(): YouTubeAccessView {
    return checked ? youtubeAccessView(connection.status, connection.error !== null) : "checking";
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
    refresh,
    start() {
      const lookAgain = () => {
        if (document.visibilityState === "visible") void refresh();
      };
      void refresh();
      const timer = window.setInterval(() => {
        if (currentView() !== "granted") lookAgain();
      }, WAITING_POLL_MS);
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
