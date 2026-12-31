// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { continuesDictation } from "./editing-run";
import { createDocumentDictationPage, dictationTargetOf, dictationTargetsIn } from "./page";

function render(html: string): void {
  document.body.innerHTML = html;
}

function element<T extends HTMLElement = HTMLElement>(selector: string): T {
  const found = document.querySelector<T>(selector);
  if (!found) throw new Error(`missing ${selector}`);
  return found;
}

function caretAt(node: Node, offset: number): void {
  document.getSelection()?.setBaseAndExtent(node, offset, node, offset);
}

function textOf(selector: string): Text {
  const node = element(selector).firstChild;
  if (!(node instanceof Text)) throw new Error("missing text");
  return node;
}

/** Applies the native command to the selection, as a browser does. */
function nativeCommand(command: string, _ui?: boolean, value = ""): boolean {
  const active = document.activeElement;
  if (active instanceof HTMLTextAreaElement || active instanceof HTMLInputElement) {
    active.setRangeText(command === "delete" ? "" : value, active.selectionStart ?? 0, active.selectionEnd ?? 0, "end");
    return true;
  }
  const range = document.getSelection()?.getRangeAt(0);
  range?.deleteContents();
  if (value !== "") {
    const text = document.createTextNode(value);
    range?.insertNode(text);
    caretAt(text, value.length);
  }
  return true;
}

beforeEach(() => {
  Object.defineProperty(document, "execCommand", { configurable: true, value: vi.fn(nativeCommand) });
});

afterEach(() => {
  render("");
  Reflect.deleteProperty(document, "execCommand");
});

describe("dictation targets", () => {
  it("accepts prose fields and refuses secrets, read-only fields, other inputs, and terminals", () => {
    render(`
      <input id="text"><input id="search" type="search"><textarea id="area"></textarea>
      <input id="password" type="password"><input id="date" type="date"><input id="readonly" readonly>
      <textarea id="disabled" disabled></textarea>
      <div class="xterm"><textarea id="terminal"></textarea></div>
      <div id="off" contenteditable="false"><span>Label</span></div>
    `);
    expect(dictationTargetsIn(document.body).map(({ id }) => id)).toEqual(["text", "search", "area"]);
    expect(dictationTargetOf(element("#off span"))).toBeNull();
    expect(dictationTargetOf(null)).toBeNull();
  });

  it("uses the editable element that owns the focus, also as the scope itself", () => {
    render(`<div id="host" contenteditable="true"><p><b id="inner">Bold</b></p></div>`);
    expect(dictationTargetOf(element("#inner"))).toBe(element("#host"));
    expect(dictationTargetsIn(element("#host"))).toEqual([element("#host")]);
  });
});

describe("dictation in a document", () => {
  it("edits a text area at its caret", () => {
    render(`<textarea>Buy mild today</textarea>`);
    const area = element<HTMLTextAreaElement>("textarea");
    area.focus();
    area.setSelectionRange(8, 8);
    const page = createDocumentDictationPage(document);
    expect(page.active()).toBe(area);
    expect(page.caret(area)).toEqual({ before: "Buy mild", collapsed: true });
    page.replace(area, 1, "k", 1);
    expect(area.value).toBe("Buy milk today");
    expect(page.following(area)).toBe(" ");
  });

  it("reads only the paragraph of the caret, across marks and without the empty line sentinel", () => {
    render(`<div id="host" contenteditable="true" tabindex="0"><p>Earlier</p><p id="now">\u200bOne <b>two</b> three</p></div>`);
    element("#host").focus();
    const last = element("#now").lastChild;
    if (!last) throw new Error("missing text");
    caretAt(last, 3);
    const page = createDocumentDictationPage(document);
    expect(page.caret(element("#host"))).toEqual({ before: "One two th", collapsed: true });
    expect(page.following(element("#host"))).toBe("r");
  });

  it("replaces characters across marks", () => {
    render(`<div id="host" contenteditable="true" tabindex="0"><p>One <b>two</b> th</p></div>`);
    const host = element("#host");
    host.focus();
    const last = element("p").lastChild;
    if (!last) throw new Error("missing text");
    caretAt(last, 3);
    createDocumentDictationPage(document).replace(host, 5, "en", 1);
    expect(host.textContent).toBe("One ten");
  });

  it("lets an editor that applies its own edits take the change", () => {
    render(`<div id="host" contenteditable="true" tabindex="0">Hello</div>`);
    const host = element("#host");
    host.focus();
    caretAt(textOf("#host"), 5);
    const seen: Array<{ type: string; data: string | null; selected: string; continues: boolean }> = [];
    host.addEventListener("beforeinput", (event) => {
      event.preventDefault();
      seen.push({
        type: event.inputType,
        data: event.data,
        selected: document.getSelection()?.toString() ?? "",
        continues: continuesDictation(10),
      });
    });
    const page = createDocumentDictationPage(document);
    page.replace(host, 2, "p", 10);
    page.replace(host, 0, "", 10);
    page.replace(host, 1, "", 11);
    expect(seen).toEqual([
      { type: "insertText", data: "p", selected: "lo", continues: true },
      { type: "deleteContentBackward", data: null, selected: "llo", continues: false },
    ]);
    expect(document.execCommand).not.toHaveBeenCalled();
    expect(continuesDictation(10)).toBe(false);
  });

  it("returns to the caret an editor had when it lost the focus, or to its end", () => {
    render(`<div id="one" contenteditable="true" tabindex="0">First text</div><div id="two" contenteditable="true" tabindex="0">Second</div><button>Go</button>`);
    const page = createDocumentDictationPage(document);
    const one = element("#one");
    one.focus();
    caretAt(textOf("#one"), 5);
    page.rememberCaret(one);
    element("button").focus();
    document.getSelection()?.removeAllRanges();
    page.focus(one);
    expect(document.activeElement).toBe(one);
    expect(page.caret(one)?.before).toBe("First");
    page.focus(element("#two"));
    expect(page.caret(element("#two"))?.before).toBe("Second");
  });
});
