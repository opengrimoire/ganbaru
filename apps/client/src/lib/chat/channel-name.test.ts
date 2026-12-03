// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { applyChannelNameDraft, channelName, channelNameDraft, channelNameTaken } from "./channel-name";

describe("Channel name drafts", () => {
  it("lowercases and turns spaces into dashes as the person types", () => {
    expect(channelNameDraft("Test")).toBe("test");
    expect(channelNameDraft("Test channel")).toBe("test-channel");
    expect(channelNameDraft("Test ")).toBe("test-");
  });

  it("collapses runs of spaces and the dashes around them into one dash", () => {
    expect(channelNameDraft("release   notes")).toBe("release-notes");
    expect(channelNameDraft("release - notes")).toBe("release-notes");
    expect(channelNameDraft("release-\tnotes")).toBe("release-notes");
  });

  it("keeps dashes the person typed without spaces", () => {
    expect(channelNameDraft("a--b")).toBe("a--b");
  });

  it("drops a leading hash, leading spaces, control characters, and path separators", () => {
    expect(channelNameDraft("  #Design")).toBe("design");
    expect(channelNameDraft("a/b\\c\u0007d")).toBe("abcd");
  });

  it("turns a pasted line break into a dash", () => {
    expect(channelNameDraft("first\nsecond")).toBe("first-second");
  });

  it("lowercases letters outside ASCII", () => {
    expect(channelNameDraft("Ñandú Équipe")).toBe("ñandú-équipe");
  });
});

describe("Channel names", () => {
  it("trims dashes at the ends of the saved name", () => {
    expect(channelName("Test channel ")).toBe("test-channel");
    expect(channelName("-launch-")).toBe("launch");
  });

  it("is empty when nothing nameable remains", () => {
    expect(channelName("  # - ")).toBe("");
  });
});

describe("Name field rewriting", () => {
  function field(value: string, caret: number): HTMLInputElement {
    const input = document.createElement("input");
    input.value = value;
    input.setSelectionRange(caret, caret);
    return input;
  }

  it("rewrites the field and keeps the caret after the typed space", () => {
    const input = field("Test channel", 5);
    expect(applyChannelNameDraft(input)).toBe("test-channel");
    expect(input.value).toBe("test-channel");
    expect(input.selectionStart).toBe(5);
  });

  it("keeps the caret in place when a space is typed in the middle", () => {
    const input = field("ab cd", 3);
    applyChannelNameDraft(input);
    expect(input.value).toBe("ab-cd");
    expect(input.selectionStart).toBe(3);
  });

  it("leaves a field that already holds a draft untouched", () => {
    const input = field("ready", 2);
    expect(applyChannelNameDraft(input)).toBe("ready");
    expect(input.selectionStart).toBe(2);
  });
});

describe("Taken channel names", () => {
  const channels = [
    { id: "a", projectId: "p", name: "general" },
    { id: "b", projectId: "p", name: "design" },
    { id: "c", projectId: "q", name: "launch" },
  ];

  it("finds a name another channel of the project holds, as it would save", () => {
    expect(channelNameTaken(channels, "p", "Design ", null)).toBe(true);
  });

  it("lets a renamed channel keep its own name", () => {
    expect(channelNameTaken(channels, "p", "design", "b")).toBe(false);
  });

  it("ignores channels of other projects and empty names", () => {
    expect(channelNameTaken(channels, "p", "launch", null)).toBe(false);
    expect(channelNameTaken(channels, "p", " ", null)).toBe(false);
  });
});
