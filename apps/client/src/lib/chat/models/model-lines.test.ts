import { describe, expect, it } from "vitest";
import fixture from "../../../../test-fixtures/chat-model-names.json";
import {
  compareVersionsDescending,
  everyAccountHasLine,
  familyMaker,
  familyModelLines,
  isLineAlias,
  isModelLineName,
  makerVersion,
  modelLine,
  modelMaker,
  modelMakerById,
  namesParameterCount,
  newestModelOfLine,
  shortModelName,
  type NamedModel,
  type OfferedModel,
} from "./model-lines";

function named(id: string, displayName = id): NamedModel {
  return { id, displayName };
}

function offered(id: string, displayName = id, availability: OfferedModel["availability"] = "available"): OfferedModel {
  return { id, displayName, availability };
}

describe("the names the backend reads the same way", () => {
  it.each(fixture.names)("shortens $name ($id) of $family to $short", ({ family, id, name, short }) => {
    expect(shortModelName(family, named(id, name))).toBe(short);
  });

  it.each(fixture.newest)("picks $newest as the newest $line of $family", ({ family, line, models, newest }) => {
    const catalog = models.map(([id, name]) => offered(id!, name));
    expect(newestModelOfLine(family, line, catalog)?.id ?? null).toBe(newest);
  });

  it.each(fixture.aliases)("reads $id ($name) of $family as an alias: $alias", ({ family, id, name, alias }) => {
    expect(isLineAlias(family, named(id, name))).toBe(alias);
  });
});

describe("newestModelOfLine", () => {
  it("skips models that cannot be selected", () => {
    expect(newestModelOfLine("claude", "opus", [
      offered("claude-opus-4-7", "Opus 4.7"),
      offered("claude-opus-4-9", "Opus 4.9", "unavailable"),
      offered("claude-opus-5", "Opus 5", "deprecated"),
      offered("claude-opus-4-8", "Opus 4.8"),
    ])?.id).toBe("claude-opus-4-8");
  });

  it("knows no line of a family that serves several companies", () => {
    expect(newestModelOfLine("github", "opus", [offered("claude-opus-5.5", "Claude Opus 5.5")])).toBeNull();
  });
});

describe("model makers", () => {
  it("reads the maker from the brand, then the provider, then the line", () => {
    expect(modelMaker("google", named("claude-opus-5-5", "Claude Opus 5.5"))?.id).toBe("anthropic");
    expect(modelMaker("codex", named("sol", "Sol 6.2"))?.id).toBe("openai");
    expect(modelMaker("kiro", named("sonnet-5", "Sonnet 5"))?.id).toBe("anthropic");
    expect(modelMaker("kiro", named("big-pickle", "Big Pickle"))).toBeNull();
  });

  it("does not read a chemical element as Google's without its brand", () => {
    expect(modelMaker("opencode", named("carbon-chat", "Carbon Chat"))).toBeNull();
    expect(modelMaker("opencode", named("gemini-4-carbon", "Gemini 4 Carbon"))?.id).toBe("google");
  });
});

describe("model lines", () => {
  it("gives a new element its own line and keeps numbered Gemini models out of any", () => {
    const google = familyMaker("google")!;
    expect(modelLine(google, named("gemini-5-krypton", "Gemini 5 Krypton"))).toBe("krypton");
    expect(modelLine(google, named("gemini-3.8-flash", "Gemini 3.8 Flash"))).toBeNull();
  });

  it("holds every chemical element once", () => {
    const lines = familyModelLines("google");
    expect(lines).toHaveLength(118);
    expect(new Set(lines).size).toBe(118);
  });

  it("reserves released lines, not elements no model has used", () => {
    expect(isModelLineName("Haiku")).toBe(true);
    expect(isModelLineName(" luna ")).toBe(true);
    expect(isModelLineName("Grok")).toBe(true);
    expect(isModelLineName("Krypton")).toBe(false);
    expect(isModelLineName("Reviewer")).toBe(false);
  });

  it("knows which lines every account starts with", () => {
    expect(everyAccountHasLine("claude", "opus")).toBe(true);
    expect(everyAccountHasLine("claude", "mythos")).toBe(false);
    expect(everyAccountHasLine("github", "opus")).toBe(false);
  });
});

describe("versions", () => {
  const xai = modelMakerById("xai");

  it("compares xAI versions as decimals and others part by part", () => {
    expect(compareVersionsDescending(makerVersion(xai, named("grok-4.7")), makerVersion(xai, named("grok-4.20")))).toBeLessThan(0);
    expect(compareVersionsDescending(makerVersion(null, named("glm-4.7")), makerVersion(null, named("glm-4.20")))).toBeGreaterThan(0);
  });

  it("reads no version from dates and sizes", () => {
    expect(makerVersion(null, named("claude-sonnet-4-20250514"))).toEqual([4]);
    expect(makerVersion(null, named("gpt-oss-120b"))).toEqual([]);
    expect(makerVersion(null, named("MiniMax-M2.1"))).toEqual([2, 1]);
  });

  it("puts a model without a version last", () => {
    expect([[], [1], [2, 1], [2]].sort(compareVersionsDescending)).toEqual([[2, 1], [2], [1], []]);
  });

  it("tells a parameter count from a context size", () => {
    expect(namesParameterCount(named("gpt-oss-120b"))).toBe(true);
    expect(namesParameterCount(named("mixtral-8x7b"))).toBe(true);
    expect(namesParameterCount(named("sonnet[1m]", "Sonnet 5.5 (1M context)"))).toBe(false);
  });
});
