/**
 * The longest a pane keeps showing its open page while the next page is read. A read that takes longer shows the
 * next page's loading state instead, so a slow or failing read is never hidden behind the page being left.
 */
export const NOTES_PAGE_HOLD_LIMIT_MS = 250;
