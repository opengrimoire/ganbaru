import { HOST_NAME } from "./host-config.js";
import { decisionUrl, hostFromUrl, isSupportedPageUrl } from "./page-url.js";
import { messagesFor } from "./popup-messages.js";
import { formatCountdown, popupView, remainingMsAt, ringFraction } from "./popup-view.js";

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

/**
 * URL of the page in the current tab, or of the page that the block page replaced.
 *
 * @returns {Promise<string | null>}
 */
async function currentPageUrl() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const url = tab?.url;
  if (isSupportedPageUrl(url)) return url;
  if (!url?.startsWith(chrome.runtime.getURL("blocked.html"))) return null;
  const key = `blockedPage:${new URL(url).searchParams.get("blocked")}`;
  const original = (await chrome.storage.session.get(key))[key]?.originalUrl;
  return isSupportedPageUrl(original) ? original : null;
}

/**
 * Asks the native host directly, so the popup also works while the browser still runs the
 * service worker of an earlier extension version.
 *
 * @param {string | null} url
 * @returns {Promise<unknown>} The answer, or null when the host does not give one.
 */
function requestPageState(url) {
  return new Promise((resolve) => {
    const timeout = setTimeout(() => resolve(null), ANSWER_TIMEOUT_MS);
    chrome.runtime.sendNativeMessage(
      HOST_NAME,
      {
        type: "get_page_state",
        url: url ? decisionUrl(url) : null,
        host: url ? hostFromUrl(url) : null,
      },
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
  const url = await currentPageUrl().catch(() => null);
  const response = await requestPageState(url);
  if (request !== latestRequest) return;
  view = popupView(response, view, messages, Date.now());
  render(view, url);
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
 * @param {string | null} url Page the view describes.
 */
function render(next, url) {
  elements.open.hidden = next.kind !== "open";
  elements.notice.hidden = next.kind === "open";
  elements.retry.disabled = false;
  if (next.kind === "open") {
    renderSession();
    renderSite(next.site, url);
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
  const idle = session.kind === "idle";
  const paused = session.kind === "paused";
  const remainingMs = remainingMsAt(session, Date.now());
  const fraction = idle ? 0 : ringFraction(remainingMs, session.totalMs);
  elements.open.classList.toggle("paused", paused);
  elements.time.hidden = idle;
  elements.time.textContent = idle ? "" : formatCountdown(remainingMs);
  elements.phase.textContent = idle
    ? messages.noSession
    : paused ? messages.paused : messages.phases[session.phase];
  // A round cap would still paint a dot on an empty arc.
  elements["ring-arc"].style.visibility = fraction > 0 ? "visible" : "hidden";
  elements["ring-arc"].style.strokeDasharray = `${fraction * 100} 100`;
}

/**
 * @param {import("./popup-view.js").SiteView | null} site
 * @param {string | null} url
 */
function renderSite(site, url) {
  elements.site.hidden = !site || !url;
  if (!site || !url) return;
  const pageUrl = encodeURIComponent(decisionUrl(url) ?? "");
  const icon = chrome.runtime.getURL(`/_favicon/?pageUrl=${pageUrl}&size=32`);
  if (elements["site-icon"].src !== icon) elements["site-icon"].src = icon;
  elements["site-host"].textContent = site.host;
  elements["site-host"].title = site.host;
  elements["site-status"].textContent = site.status;
  elements["site-status"].classList.toggle("blocked", site.blocked);
  elements.limit.hidden = site.limit === null;
  if (!site.limit) return;
  elements["limit-text"].textContent = site.limit.text;
  elements["limit-fill"].style.width = `${site.limit.usedFraction * 100}%`;
}

elements.retry.addEventListener("click", () => {
  elements.retry.disabled = true;
  void refresh();
});

setInterval(renderSession, 250);
void refresh();
// The service worker rechecks the open tabs when the session or the rules changed since its last
// poll. The popup does not need its answer.
chrome.runtime.sendMessage({ type: "get_status" }).catch(() => {});
