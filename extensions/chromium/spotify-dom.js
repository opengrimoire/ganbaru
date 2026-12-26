/**
 * Everything the extension knows about the structure of Spotify's web player. When Spotify changes
 * its page, this is the only file to adapt. It reads what the page shows and uses its own controls.
 *
 * The page translates its labels, so nothing here depends on their text.
 */
(() => {
  if (globalThis.ganbaruSpotify) return;

  const COVER = /\/image\/([0-9a-f]{40})(?:[?#]|$)/;
  /** Covers share one ID in several sizes. The medium one is kept, whichever size the page shows. */
  const COVER_SIZE = /^ab67616d0000(?:4851|1e02|b273)/;
  const MEDIUM_COVER = "ab67616d00001e02";
  const CLOCK = /^\d{1,3}(?::[0-5]\d){1,2}$/;
  const SCROLL_SHARE = 0.9;

  function byId(root, id) {
    return root?.querySelector(`[data-testid="${id}"]`) ?? null;
  }

  function text(element) {
    return element?.textContent?.trim() || null;
  }

  function clockMs(value) {
    if (!value || !CLOCK.test(value)) return null;
    return value.split(":").reduce((total, part) => total * 60 + Number(part), 0) * 1000;
  }

  function names(links) {
    return [...links].map(text).filter(Boolean).join(", ") || null;
  }

  function coverId(root) {
    for (const image of root?.querySelectorAll("img") ?? []) {
      const id = image.src.match(COVER)?.[1];
      if (id) return id.replace(COVER_SIZE, MEDIUM_COVER);
    }
    return null;
  }

  function barElement() {
    return byId(document, "now-playing-bar");
  }

  function range(id) {
    return byId(barElement(), id)?.querySelector('input[type="range"]') ?? null;
  }

  /** Moves a slider of the page, in steps finer than those of its keyboard control. */
  function setRange(input, value, step) {
    const before = input.step;
    input.step = step;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(input, String(value));
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
    input.step = before;
  }

  /** Reads the player bar, or null while it holds no song. */
  function bar() {
    const root = barElement();
    const link = byId(root, "context-item-link");
    const button = byId(root, "control-button-playpause");
    if (!link || !button) return null;
    const durationMs = Number(range("playback-progressbar")?.max);
    const path = link.getAttribute("href");
    const title = text(link);
    const creator = names(root.querySelectorAll('a[href*="/artist/"]'));
    return {
      title,
      creator,
      imageId: coverId(root),
      song: /\/album\//.test(path ?? ""),
      key: [path, title, creator].join("\n"),
      positionMs: clockMs(text(byId(root, "playback-position"))),
      durationMs: Number.isFinite(durationMs) && durationMs > 0 ? Math.round(durationMs) : null,
      label: button.getAttribute("aria-label"),
    };
  }

  function volume() {
    const input = range("volume-bar");
    if (!input) return null;
    // The slider rounds what it shows to its step. The page keeps the exact number beside it.
    const exact = Number(input.getAttribute("value") ?? Number.NaN);
    const shown = Number(input.value);
    return Math.abs(exact - shown) <= Number(input.step || 0.1) ? exact : shown;
  }

  function trackPage() {
    const page = document.querySelector('main [data-testid="track-page"]');
    const title = text(page?.querySelector("h1"));
    if (!title) return null;
    const play = byId(byId(page, "action-bar-row"), "play-button");
    return {
      title,
      creator: names(page.querySelectorAll('[data-testid="creator-link"]')),
      imageId: coverId(byId(page, "entity-image")),
      playable: play !== null && !play.disabled && play.getAttribute("aria-disabled") !== "true",
      label: play?.getAttribute("aria-label") ?? null,
    };
  }

  /** Whether the bar and the song page name the same song. One of them may add a suffix. */
  function sameSong(current, page) {
    if (!current?.song || !current.title || !page) return false;
    const [shown, expected] = [current.title, page.title].map((title) => title.toLowerCase());
    return shown.startsWith(expected) || expected.startsWith(shown);
  }

  function readRow(row) {
    const link = row.querySelector('a[href*="/track/"]');
    const mediaId = link?.getAttribute("href").match(/\/track\/([A-Za-z0-9]{22})/)?.[1] ?? null;
    const clocks = [...row.querySelectorAll("*")]
      .filter((element) => element.childElementCount === 0)
      .map((element) => clockMs(text(element)))
      .filter((value) => value !== null);
    return {
      index: Number(row.closest('[role="row"]')?.getAttribute("aria-rowindex")) - 1,
      item: mediaId && {
        mediaId,
        title: text(link),
        creator: names(row.querySelectorAll('a[href*="/artist/"]')),
        imageId: coverId(row),
        durationMs: clocks.at(-1) ?? null,
      },
    };
  }

  function inView(element, box) {
    const area = element.getBoundingClientRect();
    const view = box.getBoundingClientRect();
    return area.bottom > view.top && area.top < view.bottom;
  }

  globalThis.ganbaruSpotify = {
    barElement,
    bar,
    volume,
    trackPage,
    sameSong,

    /** Whether the page asks to log in, which it does in place of the account menu. */
    signedOut: () => byId(document, "login-button") !== null,

    /** Whether the page built its frame, so it can follow a song change. */
    ready: () => document.querySelector("main") !== null && barElement() !== null,

    setVolume(value) {
      const input = range("volume-bar");
      if (input) setRange(input, value, "0.01");
    },

    seek(positionMs) {
      const input = range("playback-progressbar");
      if (input) setRange(input, positionMs, "1");
      return input !== null;
    },

    togglePlayback: () => byId(barElement(), "control-button-playpause")?.click(),

    /** Presses the large play button of the song page. */
    startTrackPage() {
      byId(document.querySelector('main [data-testid="track-page"]'), "play-button")?.click();
    },

    /** Changes the song inside the page, as its own links do, so the player keeps its sound. */
    openTrack(trackId) {
      history.pushState({}, "", `/track/${trackId}`);
      dispatchEvent(new PopStateEvent("popstate", { state: history.state }));
    },

    /**
     * Reads the song of a song page. The bar has its full name and length once the page loaded it.
     */
    readSong() {
      const page = trackPage();
      const current = bar();
      const loaded = sameSong(current, page);
      return {
        signedOut: byId(document, "login-button") !== null,
        song: page && {
          title: loaded ? current.title : page.title,
          creator: (loaded ? current.creator : null) ?? page.creator,
          imageId: page.imageId ?? (loaded ? current.imageId : null),
          durationMs: loaded ? current.durationMs : null,
        },
        complete: loaded && current.durationMs !== null,
      };
    },

    /**
     * Reads the rows that a playlist page has drawn, then scrolls to the next ones. The page draws
     * only the rows near its view.
     */
    readPlaylist() {
      const page = document.querySelector('main [data-testid="playlist-page"]');
      // A second list on the page holds Spotify's suggestions.
      const grid = page?.querySelector('[role="grid"]');
      const count = Number(grid?.getAttribute("aria-rowcount")) - 1;
      const answer = { signedOut: byId(document, "login-button") !== null, title: null, total: null, rows: [], atEnd: false };
      if (!grid || !(count >= 0)) return answer;
      answer.title = text(page.querySelector("h1"));
      answer.total = count;
      answer.rows = [...grid.querySelectorAll('[data-testid="tracklist-row"]')].map(readRow)
        .filter((row) => row.index > 0);
      const box = grid.closest("[data-overlayscrollbars-viewport]");
      if (!box) return answer;
      const waiting = [...grid.querySelectorAll('[data-testid="tracklist-row-placeholder"]')]
        .some((row) => inView(row, box));
      if (waiting) return answer;
      answer.atEnd = grid.getBoundingClientRect().bottom <= box.getBoundingClientRect().bottom + 1;
      if (!answer.atEnd) box.scrollTop += box.clientHeight * SCROLL_SHARE;
      return answer;
    },
  };
})();
