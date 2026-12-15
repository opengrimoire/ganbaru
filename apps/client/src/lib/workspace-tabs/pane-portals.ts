/**
 * Elements a view moved out of its pane, such as menus and dialogs portaled to `<body>`, by the pane they came from,
 * so they hide with the pane when its view is kept mounted behind another one.
 */

/** Marks a workspace pane; portaled elements look for it among their original ancestors. */
export const WORKSPACE_PANE_ATTRIBUTE = "data-workspace-pane";

/** Hides a portaled element of a hidden pane; see `app.css`. */
const HIDDEN_PORTAL_CLASS = "kept-pane-portal-hidden";

interface PaneRecord {
  hidden: boolean;
  portals: Set<HTMLElement>;
}

const panes = new WeakMap<Element, PaneRecord>();
/** The pane each portaled element came from, so a portal opened inside another portal finds it too. */
const portalPanes = new WeakMap<Element, Element>();

function record(pane: Element): PaneRecord {
  let entry = panes.get(pane);
  if (!entry) {
    entry = { hidden: false, portals: new Set() };
    panes.set(pane, entry);
  }
  return entry;
}

/** Portaled elements made inert here, so showing them again leaves an element's own `inert` alone. */
const madeInert = new WeakSet<HTMLElement>();

function applyHidden(node: HTMLElement, hidden: boolean): void {
  node.classList.toggle(HIDDEN_PORTAL_CLASS, hidden);
  if (hidden && !node.inert) {
    node.inert = true;
    madeInert.add(node);
  } else if (!hidden && madeInert.has(node)) {
    madeInert.delete(node);
    node.inert = false;
  }
}

/** The pane an element belongs to: its pane ancestor, or the pane of the portal it sits in. */
function paneOf(element: Element | null): Element | null {
  for (let current = element; current; current = current.parentElement) {
    if (current.hasAttribute(WORKSPACE_PANE_ATTRIBUTE)) return current;
    const pane = portalPanes.get(current);
    if (pane) return pane;
  }
  return null;
}

/**
 * Records that `node`, still at its place inside a view, is about to move out of its pane, and hides it whenever the
 * pane is hidden.
 * @param node The element before it moves.
 * @returns A function that forgets the element.
 */
export function trackPanePortal(node: HTMLElement): () => void {
  const pane = paneOf(node.parentElement);
  if (!pane) return () => undefined;
  const entry = record(pane);
  entry.portals.add(node);
  portalPanes.set(node, pane);
  applyHidden(node, entry.hidden);
  return () => {
    entry.portals.delete(node);
    portalPanes.delete(node);
  };
}

/**
 * Hides or shows the elements portaled out of `pane` along with it.
 * @param pane The pane element marked with `WORKSPACE_PANE_ATTRIBUTE`.
 * @param hidden Whether the pane is hidden.
 */
export function setPanePortalsHidden(pane: Element, hidden: boolean): void {
  const entry = record(pane);
  if (entry.hidden === hidden) return;
  entry.hidden = hidden;
  for (const node of entry.portals) applyHidden(node, hidden);
}
