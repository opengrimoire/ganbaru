/**
 * Calls `onSettle` once the person has touched, scrolled, or typed on `page` and it has then rested for `restMs`.
 * Scrolling only extends a touch, so content that scrolls by itself, such as a streaming message, reports nothing.
 * Returns a function that stops watching.
 */
export function watchPageActivity(page: HTMLElement, restMs: number, onSettle: () => void): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const rest = (): void => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      timer = undefined;
      onSettle();
    }, restMs);
  };
  const extend = (): void => {
    if (timer !== undefined) rest();
  };
  const listening = new AbortController();
  // Scroll events do not bubble, so the page hears its scrollers while capturing.
  const options = { capture: true, passive: true, signal: listening.signal };
  page.addEventListener("touchend", rest, options);
  page.addEventListener("touchcancel", rest, options);
  page.addEventListener("input", rest, options);
  page.addEventListener("scroll", extend, options);
  return () => {
    clearTimeout(timer);
    listening.abort();
  };
}
