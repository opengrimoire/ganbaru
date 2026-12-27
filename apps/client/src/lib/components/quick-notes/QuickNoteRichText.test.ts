import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import QuickNoteRichText from "./QuickNoteRichText.svelte";

const plain = (content: string) => ({ content, bold: false, italic: false, underline: false });

function renderedHtml(content: string): string {
  return render(QuickNoteRichText, { props: { runs: content ? [plain(content)] : [] } }).body;
}

describe("QuickNoteRichText", () => {
  it("always renders a normal-height editable line", () => {
    expect(renderedHtml("")).toContain('data-notes-editor-sentinel="empty-line"');
  });

  it("renders every newline as an explicit editor line", () => {
    const html = renderedHtml("first\n\n");
    expect(html.match(/data-notes-editor-line="true"/gu)).toHaveLength(3);
    expect(html.match(/data-notes-editor-sentinel="empty-line"/gu)).toHaveLength(2);
  });

  it("keeps every typed space visible in the editor and the card", () => {
    const html = renderedHtml(" a  b ");
    expect(html).toContain("> a  b </span>");
    expect(html).toMatch(/<span class="[^"]*whitespace-pre-wrap[^"]*">/u);
  });

  it("adds no invisible character to the text of an empty line", () => {
    expect(renderedHtml("first\n\nlast")).not.toMatch(/[\u200b\ufeff]/u);
  });

  it("marks heading lines, including an empty heading line, and leaves body lines unmarked", () => {
    const html = render(QuickNoteRichText, {
      props: {
        runs: [
          { ...plain("Title\n\n"), heading: 1 as const },
          { ...plain("body\n"), heading: undefined },
          { ...plain("Small"), heading: 2 as const },
        ],
      },
    }).body;
    expect(html.match(/data-heading="1"/gu)).toHaveLength(2);
    expect(html.match(/data-heading="2"/gu)).toHaveLength(1);
    expect(html.match(/data-notes-editor-line="true"/gu)).toHaveLength(4);
  });
});
