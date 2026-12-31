import { editAsDictation } from "./editing-run";

/** The text around the caret of an editable element. */
export interface DictationCaret {
  /** The text before the caret, or before the selection, in its paragraph. */
  before: string;
  /** Whether nothing is selected. */
  collapsed: boolean;
}

/** The editable elements of a page, as dictation reads and writes them. */
export interface DictationPage<Target> {
  /** The editable element that has the focus. */
  active(): Target | null;
  /** The caret of `target`, or null when it has none. */
  caret(target: Target): DictationCaret | null;
  /**
   * Replaces `remove` characters before the caret, or the selection when `remove` is 0, with `insert`.
   *
   * @param startedAt When the dictated run started, so its edits undo together.
   */
  replace(target: Target, remove: number, insert: string, startedAt: number): void;
  /** The character after the caret, empty at the end of the paragraph. */
  following(target: Target): string;
  /** Gives `target` the focus with the caret where it was, or at the end. */
  focus(target: Target): void;
}

type TextField = HTMLInputElement | HTMLTextAreaElement;

/** Input types that hold prose. Others, such as passwords and dates, take no dictation. */
const TEXT_INPUT_TYPES = new Set(["text", "search"]);
/** Editors keep this sentinel in empty lines. It is not text. */
const ZERO_WIDTH_SPACE = "\u200b";
/** How much text before the caret is read. */
const CONTEXT_LENGTH = 256;
/** Selects the elements that may take dictated text. */
const EDITABLE_SELECTOR = "input, textarea, [contenteditable]:not([contenteditable='false'])";

function isTextField(element: Element): element is TextField {
  return element instanceof HTMLTextAreaElement || element instanceof HTMLInputElement;
}

/** The editable element `node` belongs to when it accepts dictated text, or null. */
export function dictationTargetOf(node: EventTarget | null): HTMLElement | null {
  if (!(node instanceof HTMLElement)) return null;
  if (isTextField(node)) {
    if (node.disabled || node.readOnly) return null;
    if (node instanceof HTMLInputElement && !TEXT_INPUT_TYPES.has(node.type)) return null;
    // A terminal reads keys through a hidden field and would run dictated words as commands.
    return node.closest(".xterm") ? null : node;
  }
  const host = node.closest<HTMLElement>("[contenteditable]");
  if (host === null || host.getAttribute("contenteditable") === "false") return null;
  // The outermost editable element owns the focus.
  const outer = host.parentElement ? dictationTargetOf(host.parentElement) : null;
  return outer ?? host;
}

/** `scope` itself and the elements inside it that accept dictated text, in document order. */
export function dictationTargetsIn(scope: HTMLElement): HTMLElement[] {
  const found = [scope, ...scope.querySelectorAll<HTMLElement>(EDITABLE_SELECTOR)].map((element) => dictationTargetOf(element));
  return [...new Set(found.filter((element): element is HTMLElement => element !== null))];
}

interface TextPoint {
  node: Node;
  offset: number;
}

/** The caret or selection of the page when it lies inside `host`, in document order. */
function rangeIn(host: HTMLElement): Range | null {
  const selection = host.ownerDocument.getSelection();
  if (!selection || selection.rangeCount === 0) return null;
  const range = selection.getRangeAt(0);
  return host.contains(range.commonAncestorContainer) ? range : null;
}

function paragraphOf(node: Node, host: HTMLElement): HTMLElement {
  let element = node instanceof HTMLElement ? node : node.parentElement;
  while (element && element !== host) {
    const display = getComputedStyle(element).display;
    if (display !== "contents" && !display.startsWith("inline")) return element;
    element = element.parentElement;
  }
  return host;
}

/** Visits the characters before `point` inside `paragraph`, last first, until `visit` returns false. */
function readBackwards(
  paragraph: HTMLElement,
  point: TextPoint,
  visit: (character: string, at: TextPoint) => boolean,
): void {
  const walker = paragraph.ownerDocument.createTreeWalker(paragraph, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
  let node: Node | null;
  let end = Infinity;
  if (point.node instanceof Text) {
    node = point.node;
    end = point.offset;
  } else {
    // The last text before an element position is the end of the child before it.
    let child: Node | null = point.offset > 0 ? point.node.childNodes[point.offset - 1] ?? null : null;
    while (child?.lastChild) child = child.lastChild;
    walker.currentNode = child ?? point.node;
    node = child ?? walker.previousNode();
  }
  if (node) walker.currentNode = node;
  while (node) {
    if (node instanceof Text) {
      for (let index = Math.min(end, node.data.length) - 1; index >= 0; index -= 1) {
        const character = node.data.charAt(index);
        if (character !== ZERO_WIDTH_SPACE && !visit(character, { node, offset: index })) return;
      }
    } else if (node instanceof HTMLBRElement) {
      const parent = node.parentNode;
      if (parent && !visit("\n", { node: parent, offset: [...parent.childNodes].indexOf(node) })) return;
    }
    end = Infinity;
    node = walker.previousNode();
  }
}

function hostCaret(host: HTMLElement): DictationCaret | null {
  const range = rangeIn(host);
  if (!range) return null;
  const characters: string[] = [];
  readBackwards(paragraphOf(range.startContainer, host), { node: range.startContainer, offset: range.startOffset }, (character) => {
    characters.push(character);
    return characters.length < CONTEXT_LENGTH;
  });
  return { before: characters.reverse().join("").replaceAll("\u00a0", " "), collapsed: range.collapsed };
}

function selectBeforeHostCaret(host: HTMLElement, length: number): void {
  const range = rangeIn(host);
  if (!range || length === 0) return;
  let left = length;
  let start: TextPoint | null = null;
  readBackwards(paragraphOf(range.startContainer, host), { node: range.startContainer, offset: range.startOffset }, (_, at) => {
    start = at;
    left -= 1;
    return left > 0;
  });
  if (start === null) return;
  const { node, offset } = start as TextPoint;
  host.ownerDocument.getSelection()?.setBaseAndExtent(node, offset, range.endContainer, range.endOffset);
}

function hostFollowing(host: HTMLElement): string {
  const range = rangeIn(host);
  if (!range) return "";
  const paragraph = paragraphOf(range.endContainer, host);
  const rest = host.ownerDocument.createRange();
  rest.selectNodeContents(paragraph);
  rest.setStart(range.endContainer, range.endOffset);
  return rest.toString().replaceAll(ZERO_WIDTH_SPACE, "").charAt(0);
}

/**
 * Types over the selection of `target` the way the keyboard does. Editors that apply `beforeinput` themselves take the
 * edit from that event, which not every WebView sends for a command.
 */
function type(target: HTMLElement, text: string): void {
  const inputType = text === "" ? "deleteContentBackward" : "insertText";
  const event = new InputEvent("beforeinput", {
    inputType,
    data: text === "" ? null : text,
    bubbles: true,
    cancelable: true,
    composed: true,
  });
  if (!target.dispatchEvent(event)) return;
  // No other API edits an editable element and keeps its native undo history.
  target.ownerDocument.execCommand(text === "" ? "delete" : "insertText", false, text);
}

/** The editable elements of `root`, with the caret each contenteditable had when it lost the focus. */
export function createDocumentDictationPage(root: Document): DictationPage<HTMLElement> & {
  /** Remembers the caret of the editable element that loses the focus. */
  rememberCaret(target: HTMLElement): void;
} {
  const carets = new WeakMap<HTMLElement, Range>();
  return {
    active: () => dictationTargetOf(root.activeElement),
    caret(target) {
      if (!isTextField(target)) return hostCaret(target);
      const { selectionStart: start, selectionEnd: end } = target;
      if (start === null || end === null) return null;
      return { before: target.value.slice(Math.max(0, start - CONTEXT_LENGTH), start), collapsed: start === end };
    },
    replace(target, remove, insert, startedAt) {
      if (remove === 0 && insert === "") return;
      editAsDictation(startedAt, () => {
        if (!isTextField(target)) selectBeforeHostCaret(target, remove);
        else if (remove > 0) {
          const start = target.selectionStart ?? 0;
          target.setSelectionRange(Math.max(0, start - remove), target.selectionEnd ?? start);
        }
        type(target, insert);
      });
    },
    following(target) {
      return isTextField(target) ? target.value.charAt(target.selectionEnd ?? target.value.length) : hostFollowing(target);
    },
    focus(target) {
      if (root.activeElement === target) return;
      const kept = carets.get(target);
      target.focus({ preventScroll: true });
      if (isTextField(target)) return;
      const selection = root.getSelection();
      if (!selection) return;
      if (kept && kept.startContainer.isConnected && target.contains(kept.commonAncestorContainer)) {
        selection.setBaseAndExtent(kept.startContainer, kept.startOffset, kept.endContainer, kept.endOffset);
      } else {
        selection.selectAllChildren(target);
        selection.collapseToEnd();
      }
    },
    rememberCaret(target) {
      const range = isTextField(target) ? null : rangeIn(target);
      if (range) carets.set(target, range.cloneRange());
    },
  };
}
