import { blockedView } from "./blocked-view.js";
import { messagesFor } from "./messages.js";

const VISIBLE_REFRESH_MS = 5_000;
const HIDDEN_REFRESH_MS = 30_000;
const SHOWN_AGAIN_REFRESH_MS = 1_000;
/** A site must stay unblocked this long before the tab returns to it. */
const RELEASE_CONFIRMATION_MS = 3_000;

const messages = messagesFor(navigator.language);
const blockedPageId = new URLSearchParams(location.search).get("blocked") ?? "";
const page = document.getElementById("page");
const iconElement = document.getElementById("icon");
const titleElement = document.getElementById("title");
const copyElement = document.getElementById("copy");
const detailElement = document.getElementById("detail");
const closeButton = document.getElementById("close");

let refreshTimer = 0;

/** @param {Record<string, unknown> | null} state */
function render(state) {
  const view = blockedView(state, messages);
  document.title = view.title;
  titleElement.textContent = view.title;
  copyElement.textContent = view.copy;
  detailElement.textContent = view.detail;
  if (typeof state?.host === "string" && !iconElement.src) {
    const pageUrl = encodeURIComponent(`https://${state.host}/`);
    iconElement.src = chrome.runtime.getURL(`/_favicon/?pageUrl=${pageUrl}&size=64`);
  }
  page.classList.add("ready");
}

/**
 * Reads what the service worker stored when it blocked the site, so the first paint is complete.
 *
 * @returns {Promise<Record<string, unknown> | null>}
 */
async function storedState() {
  const key = `blockedPage:${blockedPageId}`;
  return (await chrome.storage.session.get(key))[key] ?? null;
}

async function refresh() {
  clearTimeout(refreshTimer);
  const state = await chrome.runtime
    .sendMessage({ type: "refresh_blocked_page", id: blockedPageId })
    .catch(() => null);
  let delayMs = document.hidden ? HIDDEN_REFRESH_MS : VISIBLE_REFRESH_MS;
  if (state?.ok === true && state.blocked === true) render(state);
  if (state?.ok === true && state.blocked === false) {
    const waitMs = RELEASE_CONFIRMATION_MS - state.unblockedStableMs;
    if (waitMs <= 0) {
      await returnToSite(state.originalUrl);
      return;
    }
    delayMs = waitMs;
  }
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(refresh, delayMs);
}

/** @param {string} originalUrl Address the block page replaced. */
async function returnToSite(originalUrl) {
  await clearState();
  location.replace(originalUrl);
}

async function clearState() {
  await chrome.runtime
    .sendMessage({ type: "clear_blocked_page", id: blockedPageId })
    .catch(() => {});
}

document.documentElement.lang = messages.locale;
closeButton.textContent = messages.closeTab;

iconElement.addEventListener("load", () => iconElement.classList.remove("missing"));

closeButton.addEventListener("click", async () => {
  await clearState();
  const tab = await chrome.tabs.getCurrent();
  if (tab?.id !== undefined) await chrome.tabs.remove(tab.id);
});

document.addEventListener("visibilitychange", () => {
  if (document.hidden) return;
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(refresh, SHOWN_AGAIN_REFRESH_MS);
});

render(await storedState().catch(() => null));
void refresh();
