/**
 * Returns the window that the user used last, if a music page can open there.
 *
 * @param {typeof chrome} browser Browser API.
 * @returns {Promise<number | null>} The window ID, or null when there is no such window.
 */
export async function userWindowId(browser) {
  const window = await browser.windows.getLastFocused({ windowTypes: ["normal"] }).catch(() => null);
  return typeof window?.id === "number" && !window.incognito ? window.id : null;
}

/**
 * Brings a window to the front.
 *
 * @param {typeof chrome} browser Browser API.
 * @param {number} windowId Window to show.
 */
export async function raiseWindow(browser, windowId) {
  const window = await browser.windows.get(windowId);
  // Focus alone leaves a minimized window minimized, and its tabs hidden.
  await browser.windows.update(windowId, {
    focused: true,
    ...(window.state === "minimized" ? { state: "normal" } : {}),
  });
}

/**
 * Gives a window back to the tab the user had in front, unless they moved on already.
 *
 * @param {typeof chrome} browser Browser API.
 * @param {number} tabId Tab that was brought to the front.
 * @param {number | null} returnTo Tab that was in front before.
 */
export async function returnToTab(browser, tabId, returnTo) {
  if (returnTo === null) return;
  const current = await browser.tabs.get(tabId).catch(() => null);
  if (current?.active) await browser.tabs.update(returnTo, { active: true }).catch(() => undefined);
}
