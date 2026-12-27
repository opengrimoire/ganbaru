import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const EXTENSION_DIR = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../../extensions/chromium",
);
const PAGE_LOAD_MS = 300;
const SONG_LOAD_MS = 1000;
const CLOCK_STEP_MS = 500;

export const SONGS = {
  first: song("1", "First song", "Artist One", 200_000),
  second: song("2", "Second song", "Artist Two", 180_000),
  suggested: song("3", "Suggested song", "Artist Three", 150_000),
};

export function song(digit, title, artist, durationMs) {
  return { id: digit.repeat(22), album: digit.repeat(21) + "a", title, artist, durationMs, playable: true };
}

export function cover(digit, size = "4851") {
  return `ab67616d0000${size}${digit.repeat(24)}`;
}

export function runScript(window, file) {
  window.eval(readFileSync(path.join(EXTENSION_DIR, file), "utf8"));
}

function clock(ms) {
  const seconds = Math.floor(ms / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

/**
 * A small local copy of what Spotify's page does: it opens songs from its address, starts them by
 * itself, shows the position in its bar, and goes on with a suggestion after the end.
 */
export function openSpotify({ visible = true, open = SONGS.first, labels = ["Reproducir", "Pausar"], signedOut = false, volume = 0.8 } = {}) {
  const dom = new JSDOM(
    `<!doctype html><body><main></main><aside data-testid="now-playing-bar"></aside></body>`,
    { url: `https://open.spotify.com/track/${open.id}`, runScripts: "outside-only" },
  );
  const { window } = dom;
  const { document } = window;
  for (const name of ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"]) {
    window[name] = globalThis[name];
  }
  const player = {
    visible,
    shown: visible,
    item: null,
    positionMs: 0,
    playing: false,
    volume,
    /** Ads to play before the next song, as lengths. */
    ads: [],
    ad: null,
    volumes: [],
    seeks: [],
    clicks: 0,
    autoplays: true,
    stopped: false,
  };
  Object.defineProperty(document, "visibilityState", { get: () => (player.visible ? "visible" : "hidden") });

  const main = document.querySelector("main");
  const root = document.querySelector("aside");

  function renderPage() {
    const id = window.location.pathname.split("/").at(-1);
    const shown = Object.values(SONGS).find((entry) => entry.id === id);
    main.innerHTML = signedOut ? `<button data-testid="login-button"></button>` : "";
    if (!shown) return;
    main.innerHTML += `<section data-testid="track-page">
      <div data-testid="entity-image"><img src="https://i.scdn.co/image/${cover(id[0], "b273")}"></div>
      <h1>${shown.title}</h1><a data-testid="creator-link" href="/artist/a">${shown.artist}</a>
      <div data-testid="action-bar-row"><button data-testid="play-button" ${shown.playable ? "" : "disabled"}></button></div>
    </section>`;
    main.querySelector('[data-testid="play-button"]').addEventListener("click", () => {
      player.clicks += 1;
      if (player.item?.id === shown.id) player.playing = !player.playing;
      else start(shown);
      renderBar();
    });
  }

  function renderBar() {
    const shown = player.ad ?? player.item;
    if (!shown) {
      root.innerHTML = "";
      return;
    }
    if (!root.firstElementChild) {
      root.innerHTML = `<img data-testid="cover-art-image">
        <a data-testid="context-item-link"></a><a class="artist"></a>
        <button data-testid="control-button-playpause"></button>
        <div data-testid="playback-position"></div>
        <div data-testid="playback-progressbar"><input type="range" min="0" step="5000"></div>
        <div data-testid="volume-bar"><input type="range" min="0" max="1" step="0.1"></div>`;
      root.querySelector("button").addEventListener("click", () => {
        player.clicks += 1;
        player.playing = !player.playing;
        renderBar();
      });
      const [progress, volumeInput] = root.querySelectorAll("input");
      progress.addEventListener("change", () => {
        player.positionMs = Number(progress.value);
        player.seeks.push(player.positionMs);
        renderBar();
      });
      volumeInput.addEventListener("change", () => {
        player.volume = Number(volumeInput.value);
        player.volumes.push(player.volume);
        renderBar();
      });
    }
    const link = root.querySelector('[data-testid="context-item-link"]');
    link.setAttribute("href", player.ad ? "https://ads.example/" : `/album/${shown.album}`);
    link.textContent = shown.title;
    const artist = root.querySelector(".artist");
    artist.setAttribute("href", player.ad ? "#" : `/artist/${shown.id}`);
    artist.textContent = shown.artist;
    root.querySelector("img").src = player.ad ? "" : `https://i.scdn.co/image/${cover(shown.id[0])}`;
    root.querySelector("button").setAttribute("aria-label", labels[player.playing ? 1 : 0]);
    root.querySelector('[data-testid="playback-position"]').textContent = clock(player.positionMs);
    const [progress, volumeInput] = root.querySelectorAll("input");
    progress.max = String(shown.durationMs);
    progress.value = String(player.positionMs);
    volumeInput.value = String(player.volume);
    volumeInput.setAttribute("value", String(player.volume));
  }

  function start(next) {
    player.item = next;
    player.positionMs = 0;
    player.playing = true;
    const adMs = player.ads.shift();
    player.ad = adMs === undefined ? null : { title: "Advertisement", artist: "Brand", durationMs: adMs };
    renderBar();
  }

  function openAddress() {
    setTimeout(() => {
      renderPage();
      const id = window.location.pathname.split("/").at(-1);
      const next = Object.values(SONGS).find((entry) => entry.id === id);
      if (next?.playable && player.autoplays && !signedOut) setTimeout(() => start(next), SONG_LOAD_MS);
    }, PAGE_LOAD_MS);
  }

  window.addEventListener("popstate", openAddress);
  setInterval(() => {
    if (!player.playing || !player.shown || player.stopped) return;
    player.positionMs += CLOCK_STEP_MS;
    const length = (player.ad ?? player.item).durationMs;
    if (player.positionMs >= length) {
      if (player.ad) {
        player.ad = null;
        player.positionMs = 0;
      } else {
        start(SONGS.suggested);
      }
    }
    renderBar();
  }, CLOCK_STEP_MS);
  openAddress();

  return {
    window,
    document,
    player,
    start,
    renderBar,
    /** Brings the tab to the front, after which its media also plays hidden. */
    show() {
      player.visible = true;
      player.shown = true;
    },
    get songId() {
      return player.item?.id ?? null;
    },
  };
}
