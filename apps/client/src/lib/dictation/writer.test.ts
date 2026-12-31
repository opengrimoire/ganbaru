import { describe, expect, it } from "vitest";
import { createTestClock, createTestPage, dictatedWords, testText, type TestText } from "./test-kit";
import { createDictationWriter, DICTATION_SETTLE_MS } from "./writer";

function setup(text: TestText | null = testText()) {
  const page = createTestPage(text);
  const clock = createTestClock();
  return { page, clock, writer: createDictationWriter(page, clock, () => "en") };
}

describe("dictation writer", () => {
  it("moves with the caret and leaves the words already said where they are", () => {
    const text = testText();
    const { writer, clock } = setup(text);
    writer.receive([], dictatedWords("First idea"));
    text.value = `Intro. \n${text.value}`;
    text.start = text.end = "Intro. ".length;
    writer.receive(dictatedWords("First idea"), dictatedWords("Second", 1));
    clock.advance(DICTATION_SETTLE_MS);
    expect(text.value).toBe("Intro. Second\nFirst idea");
  });

  it("keeps its place while an editor shows an edit late", () => {
    const text = testText();
    const { page, writer, clock } = setup(text);
    page.lag = true;
    writer.receive([], dictatedWords("One"));
    writer.receive([], dictatedWords("One two"));
    page.settle();
    page.lag = false;
    writer.write();
    clock.advance(DICTATION_SETTLE_MS * 2);
    expect(text.value).toBe("One two");
  });

  it("holds words while nothing editable has the focus and writes them where the user goes next", () => {
    const first = testText();
    const second = testText("Second: ");
    const { page, writer } = setup(first);
    writer.receive(dictatedWords("Hello"), []);
    page.focused = null;
    writer.receive(dictatedWords("there", 0.5), []);
    writer.receive(dictatedWords("friend", 1), []);
    expect(first.value).toBe("Hello");
    page.focused = second;
    writer.write();
    expect([first.value, second.value]).toEqual(["Hello", "Second: there friend"]);
  });

  it("returns to the text it wrote in when the dictation ends without focus", () => {
    const text = testText();
    const { page, writer } = setup(text);
    page.focused = null;
    writer.receive(dictatedWords("Last words."), []);
    expect(text.value).toBe("");
    writer.finish();
    expect(text.value).toBe("Last words.");
  });

  it("replaces a selection made before speaking but waits for a selection made later", () => {
    const text: TestText = { value: "Buy milk", start: 4, end: 8 };
    const { writer } = setup(text);
    writer.receive(dictatedWords("bread"), []);
    expect(text.value).toBe("Buy bread");
    text.start = 0;
    text.end = 3;
    writer.receive(dictatedWords("today", 0.5), []);
    expect(text.value).toBe("Buy bread");
    text.start = text.end = text.value.length;
    writer.write();
    expect(text.value).toBe("Buy bread today");
  });

  it("separates the last word from the word after the caret", () => {
    const text = testText("Hello world");
    text.start = text.end = "Hello ".length;
    const { writer } = setup(text);
    writer.receive(dictatedWords("brave"), []);
    writer.finish();
    expect(text.value).toBe("Hello brave world");
  });

  it("separates the last word in the same edit, for an editor that shows edits late", () => {
    const text = testText("Hello world");
    text.start = text.end = "Hello ".length;
    const { page, writer } = setup(text);
    page.lag = true;
    writer.receive(dictatedWords("brave"), []);
    page.settle();
    writer.receive(dictatedWords("new", 0.5), []);
    writer.receive([], []);
    page.settle();
    expect(text.value).toBe("Hello brave newworld");
    page.focused = null;
    writer.receive(dictatedWords("old", 1), []);
    writer.finish();
    page.settle();
    expect(text.value).toBe("Hello brave new old world");
  });

  it("adds no space when nothing was said", () => {
    const text = testText("Hello world");
    text.start = text.end = 5;
    const { writer } = setup(text);
    writer.finish();
    expect(text.value).toBe("Hello world");
  });

  it("drops waiting words after a cancel", () => {
    const text = testText();
    const { page, writer } = setup(text);
    page.focused = null;
    writer.receive(dictatedWords("Never"), []);
    writer.cancel();
    page.focused = text;
    writer.write();
    expect(text.value).toBe("");
  });
});
