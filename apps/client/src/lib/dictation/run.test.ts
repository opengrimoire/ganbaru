import { describe, expect, it } from "vitest";
import { endsMidSentence, planDictationEdit, startDictationRun, type DictationRun } from "./run";
import type { DictationLanguage } from "./languages";
import type { DictationWord } from "./types";

/** Words of 0.4 seconds each, one after another from `start`. A leading `+` joins a word to the one before it. */
function words(text: string, start = 0): DictationWord[] {
  return text.split(" ").filter(Boolean).map((part, index) => ({
    text: part.replace(/^\+/u, ""),
    join: part.startsWith("+"),
    start: start + index * 0.4,
    end: start + index * 0.4 + 0.4,
  }));
}

function editor(initial = "", language: DictationLanguage = "en") {
  let text = initial;
  let run: DictationRun = startDictationRun();
  return {
    get text() { return text; },
    get run() { return run; },
    hear(committed: string, pending: string, start = 0) {
      const final = words(committed, start);
      const edit = planDictationEdit(run, { committed: final, pending: words(pending, start + final.length * 0.4) }, text, language);
      text = text.slice(0, text.length - edit.remove) + edit.insert;
      run = edit.run;
      return edit;
    },
  };
}

describe("planning dictated text", () => {
  it("replaces only the pending words that changed", () => {
    const page = editor();
    page.hear("", "The whether is");
    const edit = page.hear("", "The weather is");
    expect(page.text).toBe("The weather is");
    expect(edit).toMatchObject({ remove: "hether is".length, insert: "eather is" });
  });

  it("keeps final words and continues after them", () => {
    const page = editor();
    page.hear("Hello there.", "How");
    page.hear("How are", "you");
    page.hear("you +?", "");
    expect(page.text).toBe("Hello there. How are you?");
    expect(page.run.tail).toBe("");
  });

  it("removes pending words that the recognizer takes back", () => {
    const page = editor("Note:");
    page.hear("", "um");
    expect(page.text).toBe("Note: um");
    page.hear("", "");
    expect(page.text).toBe("Note:");
  });

  it("separates the first word from the text before the caret only where a space belongs", () => {
    for (const [before, after] of [["Done.", "Done. Next"], ["Done. ", "Done. Next"], ["(", "(Next"], ["", "Next"], ["One\n", "One\nNext"]]) {
      const page = editor(before);
      page.hear("", "Next");
      expect(page.text).toBe(after);
    }
  });

  it("lowercases the first word in the middle of a sentence while it is pending and when it is final", () => {
    const page = editor("mañana voy", "es");
    page.hear("", "Al");
    expect(page.text).toBe("mañana voy al");
    page.hear("Al mercado.", "Luego");
    expect(page.text).toBe("mañana voy al mercado. Luego");
  });

  it("keeps the capitals that are not from the start of a sentence", () => {
    const english = editor("and then");
    english.hear("I'm sure", "");
    expect(english.text).toBe("and then I'm sure");
    const acronym = editor("the");
    acronym.hear("NASA launch", "");
    expect(acronym.text).toBe("the NASA launch");
    const italian = editor("poi", "it");
    italian.hear("I ragazzi", "");
    expect(italian.text).toBe("poi i ragazzi");
    const german = editor("und", "de");
    german.hear("Hunde bellen", "");
    expect(german.text).toBe("und Hunde bellen");
  });

  it("writes Chinese and Japanese without spaces", () => {
    const chinese = editor("你好。", "zh-Hans");
    chinese.hear("世界", "再见");
    expect(chinese.text).toBe("你好。世界再见");
    chinese.hear("再见", "Hello world");
    expect(chinese.text).toBe("你好。世界再见Hello world");
    const japanese = editor("Hi", "ja");
    japanese.hear("", "世界");
    expect(japanese.text).toBe("Hi世界");
  });

  it("leaves out words said before the run started", () => {
    const edit = planDictationEdit(startDictationRun(0.8), { committed: words("old words new"), pending: [] }, "", "en");
    expect(edit.insert).toBe("new");
    expect(edit.run.until).toBeCloseTo(1.2);
  });

  it("does not split a surrogate pair", () => {
    const page = editor();
    page.hear("", "\u{1F600}");
    const edit = page.hear("", "\u{1F601}");
    expect(edit.remove).toBe(2);
    expect(page.text).toBe("\u{1F601}");
  });

  it("knows where a sentence is still open", () => {
    expect(endsMidSentence("I went")).toBe(true);
    expect(endsMidSentence("He said, ")).toBe(true);
    for (const before of ["", "  ", "Done.", "Really?\" ", "One\n", "List:"]) expect(endsMidSentence(before)).toBe(false);
  });
});
