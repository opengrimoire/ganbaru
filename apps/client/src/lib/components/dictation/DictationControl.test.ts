// @vitest-environment jsdom
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from "vitest";
import type { DictationCandidates, DictationLanguage } from "$lib/dictation/languages";
import { DictationError, type DictationMessage } from "$lib/dictation/types";

interface OpenedSession {
  languages: DictationCandidates;
  send(message: DictationMessage): void;
  setLanguage: Mock<(language: DictationLanguage) => Promise<void>>;
  finish: Mock<() => Promise<void>>;
}

const { startMock, sessions } = vi.hoisted(() => ({ startMock: vi.fn(), sessions: new Array<unknown>() }));
vi.mock("$lib/api/dictation", () => ({ startDictation: startMock }));

import { getDictation } from "$lib/stores/dictation.svelte";
import { getDictationLanguages } from "$lib/stores/dictation-languages.svelte";
import DictationControl from "./DictationControl.svelte";

const opened = sessions as OpenedSession[];
let place: HTMLElement;
let host: HTMLElement;
let component: ReturnType<typeof mount> | null = null;

function show(): void {
  component = mount(DictationControl, { target: host, props: { place, buttonClass: "tool" } });
  flushSync();
}

function button(name: string): HTMLButtonElement {
  const found = host.querySelector<HTMLButtonElement>(`button[aria-label="${name}"]`);
  if (!found) throw new Error(`missing button ${name}`);
  return found;
}

async function heard(count: number): Promise<OpenedSession> {
  await vi.waitFor(() => {
    flushSync();
    expect(opened).toHaveLength(count);
    expect(getDictation().phase.kind).toBe("listening");
  });
  const session = opened[count - 1];
  if (!session) throw new Error("missing session");
  return session;
}

function say(session: OpenedSession, text: string): void {
  session.send({ kind: "text", committed: [{ text, join: false, start: 0, end: 1 }], pending: [] });
}

beforeEach(() => {
  localStorage.clear();
  getDictationLanguages().setDefaultLanguage("display");
  opened.length = 0;
  startMock.mockReset().mockImplementation(async (languages: DictationCandidates, _web: boolean, send: OpenedSession["send"]) => {
    const setLanguage: OpenedSession["setLanguage"] = vi.fn(async () => undefined);
    const finish: OpenedSession["finish"] = vi.fn(async () => { send({ kind: "finished" }); });
    opened.push({ languages, send, setLanguage, finish });
    return {
      setLanguage,
      finish,
      cancel: () => undefined,
    };
  });
  Object.defineProperty(document, "execCommand", {
    configurable: true,
    value: (_command: string, _ui: boolean, value: string) => {
      const field = document.activeElement as HTMLTextAreaElement;
      field.setRangeText(value, field.selectionStart, field.selectionEnd, "end");
      return true;
    },
  });
  document.body.innerHTML = `<div id="place"><textarea id="first"></textarea><textarea id="last"></textarea></div><textarea id="other"></textarea><div id="host"></div>`;
  place = document.querySelector<HTMLElement>("#place") as HTMLElement;
  host = document.querySelector<HTMLElement>("#host") as HTMLElement;
});

afterEach(async () => {
  await getDictation().finish();
  getDictation().dismiss();
  if (component) await unmount(component);
  component = null;
  document.body.innerHTML = "";
  Reflect.deleteProperty(document, "execCommand");
});

describe("DictationControl", () => {
  it("writes in the text of its place the user was in last", async () => {
    show();
    const first = document.querySelector<HTMLTextAreaElement>("#first") as HTMLTextAreaElement;
    first.focus();
    document.querySelector<HTMLTextAreaElement>("#other")?.focus();
    button("Dictate").click();
    say(await heard(1), "Hello");
    expect(document.activeElement).toBe(first);
    expect(first.value).toBe("Hello");
    button("Stop dictating").click();
    flushSync();
    expect(host.querySelector("button[aria-label='Dictate']")).not.toBeNull();
  });

  it("closes the pill at once when the user stops, and still writes the last words", async () => {
    show();
    button("Dictate").click();
    const session = await heard(1);
    session.finish.mockResolvedValueOnce(undefined);
    button("Stop dictating").click();
    flushSync();
    expect(getDictation().phase.kind).toBe("finishing");
    expect(button("Dictate").disabled).toBe(false);
    say(session, "Goodbye");
    session.send({ kind: "finished" });
    expect(document.querySelector<HTMLTextAreaElement>("#last")?.value).toBe("Goodbye");
    expect(getDictation().phase.kind).toBe("idle");
  });

  it("falls back to the last text of its place", async () => {
    show();
    button("Dictate").click();
    say(await heard(1), "Hello");
    expect(document.querySelector<HTMLTextAreaElement>("#last")?.value).toBe("Hello");
  });

  it("stops on Escape in the text and keeps the words, without closing what is around it", async () => {
    show();
    button("Dictate").click();
    say(await heard(1), "Kept");
    const around = vi.fn();
    document.body.addEventListener("keydown", around);
    const event = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
    document.activeElement?.dispatchEvent(event);
    document.body.removeEventListener("keydown", around);
    await vi.waitFor(() => expect(getDictation().phase.kind).toBe("idle"));
    expect(event.defaultPrevented).toBe(true);
    expect(around).not.toHaveBeenCalled();
    expect(document.querySelector<HTMLTextAreaElement>("#last")?.value).toBe("Kept");
  });

  it("starts in the display language", async () => {
    show();
    button("Dictate").click();
    expect((await heard(1)).languages).toEqual(["en"]);
    expect(button("Dictation language").textContent).toContain("EN");
  });

  it("finds the language when the default is automatic, and remembers the one it hears without showing it", async () => {
    getDictationLanguages().setDefaultLanguage("automatic");
    localStorage.setItem("ganbaru-dictation-language", "it");
    show();
    button("Dictate").click();
    const session = await heard(1);
    expect(session.languages).toEqual(["it", "en", "es", "pt"]);
    expect(button("Dictation language").textContent).toContain("AUTO");
    session.send({ kind: "language", language: "es" });
    flushSync();
    expect(button("Dictation language").textContent).toContain("AUTO");
    expect(localStorage.getItem("ganbaru-dictation-language")).toBe("es");
  });

  it("hears a language the user picks in this dictation only", async () => {
    getDictationLanguages().setDefaultLanguage("es");
    show();
    button("Dictate").click();
    const session = await heard(1);
    await getDictation().chooseLanguage("pt");
    flushSync();
    expect(session.setLanguage).toHaveBeenCalledWith("pt");
    expect(button("Dictation language").textContent).toContain("PT");
    await getDictation().finish();
    flushSync();
    button("Dictate").click();
    expect((await heard(2)).languages).toEqual(["es"]);
    expect(button("Dictation language").textContent).toContain("ES");
    expect(getDictationLanguages().defaultLanguage).toBe("es");
  });

  it("finds the language when the user picks automatic", async () => {
    show();
    button("Dictate").click();
    say(await heard(1), "Hello");
    await getDictation().chooseLanguage(null);
    const session = await heard(2);
    expect(session.languages).toHaveLength(4);
    expect(button("Dictation language").textContent).toContain("AUTO");
    say(session, "again");
    expect(document.querySelector<HTMLTextAreaElement>("#last")?.value).toBe("Hello again");
  });

  it("closes the microphone when its control disappears", async () => {
    show();
    button("Dictate").click();
    await heard(1);
    if (component) await unmount(component);
    component = null;
    await vi.waitFor(() => expect(getDictation().phase.kind).toBe("idle"));
  });

  it("returns to the microphone button after a failure", async () => {
    startMock.mockRejectedValue(new DictationError("denied"));
    show();
    button("Dictate").click();
    await vi.waitFor(() => expect(getDictation().failure).toBe("denied"));
    flushSync();
    expect(button("Dictate").disabled).toBe(false);
  });

  it("answers the shortcut in the text that has the focus, through its control", async () => {
    show();
    const first = document.querySelector<HTMLTextAreaElement>("#first") as HTMLTextAreaElement;
    first.focus();
    void getDictation().press();
    say(await heard(1), "Hello");
    expect(first.value).toBe("Hello");
    expect(getDictation().runsAt(place)).toBe(true);
    await getDictation().press();
    expect(getDictation().phase.kind).toBe("idle");
  });

  it("answers the shortcut in a text without a control", async () => {
    show();
    const other = document.querySelector<HTMLTextAreaElement>("#other") as HTMLTextAreaElement;
    other.focus();
    void getDictation().press();
    say(await heard(1), "Hello");
    expect(other.value).toBe("Hello");
    expect(getDictation().runsAt(null)).toBe(true);
    expect(getDictation().runsAt(place)).toBe(false);
  });

  it("asks for a text when the shortcut finds none", async () => {
    show();
    await getDictation().press();
    expect(getDictation().failure).toBe("no_text");
    expect(startMock).not.toHaveBeenCalled();
  });
});
