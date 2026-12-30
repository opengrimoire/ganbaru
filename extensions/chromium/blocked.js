import { blockedView, releaseStep } from "./blocked-view.js";
import { messagesFor } from "./messages.js";

const VISIBLE_REFRESH_MS = 5_000;
const HIDDEN_REFRESH_MS = 30_000;
const SHOWN_AGAIN_REFRESH_MS = 1_000;

const messages = messagesFor(navigator.language);
const blockedPageId = new URLSearchParams(location.search).get("blocked") ?? "";
const page = document.getElementById("page");
const iconElement = document.getElementById("icon");
const titleElement = document.getElementById("title");
const sourceElement = document.getElementById("source");
const copyElement = document.getElementById("copy");
const detailElement = document.getElementById("detail");
const closeButton = document.getElementById("close");

let refreshTimer = 0;
/** Number of the newest refresh, so a late answer cannot act after a newer one. */
let latestRefresh = 0;
/** Whether the site is free again and the tab only waits for the user to look at it. */
let releaseAwaitsView = false;

/** @param {Record<string, unknown> | null} state */
function render(state) {
  const view = blockedView(state, messages);
  document.title = view.title;
  titleElement.textContent = view.title;
  renderSource(view.source);
  copyElement.textContent = view.copy;
  detailElement.textContent = view.detail ?? "";
  detailElement.hidden = view.detail === null;
  if (typeof state?.host === "string" && !iconElement.src) {
    const pageUrl = encodeURIComponent(`https://${state.host}/`);
    iconElement.src = chrome.runtime.getURL(`/_favicon/?pageUrl=${pageUrl}&size=64`);
  }
  page.classList.add("ready");
}

/**
 * Shows what blocks the site, one part of the line for each thing it says.
 *
 * @param {import("./blocked-view.js").BlockedSource | null} source
 */
function renderSource(source) {
  const parts = source
    ? [["source-label", source.label], ["source-name", source.name], ["source-budget", source.budget]]
    : [];
  sourceElement.replaceChildren(...parts.filter(([, text]) => text).map(([className, text]) => {
    const part = document.createElement("span");
    part.className = className;
    part.textContent = text;
    return part;
  }));
  sourceElement.hidden = source === null;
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
  latestRefresh += 1;
  const request = latestRefresh;
  const state = await chrome.runtime
    .sendMessage({ type: "refresh_blocked_page", id: blockedPageId })
    .catch(() => null);
  if (request !== latestRefresh) return;
  if (state?.ok === true && state.blocked === true) render(state);
  const step = releaseStep(state, document.hidden);
  if (step.kind === "return") {
    await returnToSite(step.url);
    return;
  }
  releaseAwaitsView = step.kind === "await_view";
  const delayMs = step.kind === "confirm"
    ? step.waitMs
    : document.hidden ? HIDDEN_REFRESH_MS : VISIBLE_REFRESH_MS;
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
  refreshTimer = setTimeout(refresh, releaseAwaitsView ? 0 : SHOWN_AGAIN_REFRESH_MS);
});

// The service worker says when the session or the rules changed, so the page need not wait for
// its own next question.
chrome.runtime.onMessage.addListener((message) => {
  if (message?.type === "recheck_blocked_pages") void refresh();
});

render(await storedState().catch(() => null));
void refresh();
