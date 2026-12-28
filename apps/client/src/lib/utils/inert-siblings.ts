/**
 * Keep everything else under `<body>` out of reach while `layer` covers the app: the app root, and the menus, sheets,
 * and dialogs portaled beside it, including ones that appear or turn reachable later.
 *
 * @param layer A direct child of `<body>`.
 * @returns A function that makes the elements it disabled reachable again.
 */
export function holdSiblingsInert(layer: HTMLElement): () => void {
  const held = new Set<HTMLElement>();
  const observer = new MutationObserver((records) => {
    for (const record of records) {
      if (record.type === "attributes") hold(record.target);
      else record.addedNodes.forEach(watch);
    }
  });

  function hold(node: Node): void {
    if (!(node instanceof HTMLElement) || node === layer || node.hasAttribute("inert")) return;
    node.setAttribute("inert", "");
    held.add(node);
  }

  function watch(node: Node): void {
    if (!(node instanceof HTMLElement) || node === layer) return;
    hold(node);
    observer.observe(node, { attributes: true, attributeFilter: ["inert"] });
  }

  document.body.childNodes.forEach(watch);
  observer.observe(document.body, { childList: true });
  return () => {
    observer.disconnect();
    for (const node of held) node.removeAttribute("inert");
  };
}
