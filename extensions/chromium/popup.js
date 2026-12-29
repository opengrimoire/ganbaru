import { HOST_NAME } from "./host-config.js";
import { messagesFor } from "./messages.js";
import { SPOTIFY_ACCESS, YOUTUBE_ACCESS, withMusicAccess } from "./music-access.js";
import {
  formatCountdown,
  popupView,
  remainingMsAt,
  ringFraction,
  sessionLabel,
} from "./popup-view.js";

/** @typedef {import("./popup-view.js").PopupView} PopupView */

const REFRESH_INTERVAL_MS = 3000;
const ANSWER_TIMEOUT_MS = 5000;
/** Time the app gets to publish the next phase. */
const PHASE_CHANGE_DELAY_MS = 500;
const ENDED_PHASE_INTERVAL_MS = 1000;

const messages = messagesFor(navigator.language);
const elements = Object.fromEntries(
  [...document.querySelectorAll("[id]")].map((element) => [element.id, element]),
);

/** @type {PopupView | null} */
let view = null;
let refreshTimer = 0;
/** Number of the newest request, so a late answer cannot replace a newer one. */
let latestRequest = 0;

document.documentElement.lang = messages.locale;
elements.retry.textContent = messages.tryAgain;
elements["youtube-label"].textContent = messages.youtubeMusic;
elements["spotify-label"].textContent = messages.spotifyMusic;

/**
 * Asks the native host directly, so the popup also works while the browser still runs the
 * service worker of an earlier extension version.
 *
 * @returns {Promise<unknown>} The answer, or null when the host does not give one.
 */
async function requestPopupState() {
  const message = await withMusicAccess(chrome.permissions, { type: "get_popup_state" });
  return new Promise((resolve) => {
    const timeout = setTimeout(() => resolve(null), ANSWER_TIMEOUT_MS);
    chrome.runtime.sendNativeMessage(
      HOST_NAME,
      message,
      (response) => {
        clearTimeout(timeout);
        resolve(chrome.runtime.lastError ? null : response);
      },
    );
  });
}

async function refresh() {
  clearTimeout(refreshTimer);
  latestRequest += 1;
  const request = latestRequest;
  const response = await requestPopupState();
  if (request !== latestRequest) return;
  view = popupView(response, view);
  render(view);
  refreshTimer = setTimeout(refresh, nextRefreshDelay(view));
}

/**
 * Delay until the next question to the host, shortened so a phase change shows soon after it.
 *
 * @param {PopupView} current
 * @returns {number} Milliseconds.
 */
function nextRefreshDelay(current) {
  if (current.kind !== "open" || current.session.kind !== "running") return REFRESH_INTERVAL_MS;
  const remainingMs = remainingMsAt(current.session, Date.now());
  if (remainingMs === 0) return ENDED_PHASE_INTERVAL_MS;
  return Math.min(REFRESH_INTERVAL_MS, remainingMs + PHASE_CHANGE_DELAY_MS);
}

/**
 * @param {PopupView} next
 */
function render(next) {
  elements.open.hidden = next.kind !== "open";
  elements.notice.hidden = next.kind === "open";
  elements.retry.disabled = false;
  if (next.kind === "open") {
    renderSession();
    return;
  }
  const closed = next.kind === "closed";
  elements["notice-title"].textContent = closed ? messages.closedTitle : messages.disconnectedTitle;
  elements["notice-text"].textContent = closed ? messages.closedText : messages.disconnectedText;
  // A closed app is found again by the next refresh, so it needs no button.
  elements.retry.hidden = closed;
}

function renderSession() {
  if (view?.kind !== "open") return;
  const { session } = view;
  const paused = session.kind === "paused";
  // An ended phase has no time left to show, only that the app waits.
  const timed = session.kind === "paused" || session.kind === "running";
  const remainingMs = remainingMsAt(session, Date.now());
  const fraction = timed ? ringFraction(remainingMs, session.totalMs) : 0;
  elements.open.classList.toggle("paused", paused);
  elements.time.hidden = !timed;
  elements.time.textContent = timed ? formatCountdown(remainingMs) : "";
  elements.phase.textContent = sessionLabel(session, messages);
  // A round cap would still paint a dot on an empty arc.
  elements["ring-arc"].style.visibility = fraction > 0 ? "visible" : "hidden";
  elements["ring-arc"].style.strokeDasharray = `${fraction * 100} 100`;
}

elements.retry.addEventListener("click", () => {
  elements.retry.disabled = true;
  void refresh();
});

/**
 * Connects a switch to the site access of a music service. The browser owns the answer, so the
 * switch never guesses it.
 *
 * @param {HTMLInputElement} control Switch of the service.
 * @param {chrome.permissions.Permissions} access Site access that the switch turns on.
 */
function connectAccessSwitch(control, access) {
  async function render() {
    control.checked = await chrome.permissions.contains(access);
    control.disabled = false;
  }

  control.addEventListener("change", () => {
    // The browser asks only during the click itself, so nothing may wait before this request. Its
    // prompt closes the popup, and the service worker then learns the answer from the event.
    const change = control.checked
      ? chrome.permissions.request(access)
      : chrome.permissions.remove(access);
    void change
      .catch((error) => console.warn("Ganbaru music access:", error))
      .then(render);
  });
  chrome.permissions.onAdded.addListener(render);
  chrome.permissions.onRemoved.addListener(render);
  void render();
}

connectAccessSwitch(elements.youtube, YOUTUBE_ACCESS);
connectAccessSwitch(elements.spotify, SPOTIFY_ACCESS);

setInterval(renderSession, 250);
void refresh();
// The service worker rechecks the open tabs when the session or the rules changed since its last
// poll. The popup does not need its answer.
chrome.runtime.sendMessage({ type: "get_status" }).catch(() => {});
