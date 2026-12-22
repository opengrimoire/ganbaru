import { describe, expect, it } from "vitest";
import type { ChatAiAgentRead } from "$lib/chat/contracts";
import { agentFollowedLine, agentModelLine, agentNameProblem } from "./agent-names";

function agent(displayName: string, agentKind: ChatAiAgentRead["agentKind"], providerFamilyId = "claude") {
  return {
    agentKind,
    providerFamilyId,
    participant: {
      id: `agent:${displayName}`,
      kind: "ai_agent" as const,
      displayName,
      avatar: { schemaVersion: 1, value: {} },
      revision: 1,
      archivedAt: null,
    },
  };
}

describe("agentNameProblem", () => {
  it("accepts one trimmed word no other agent or model line holds", () => {
    expect(agentNameProblem("  Reviewer ", ["Claude", "Opus"])).toBeNull();
  });

  it("rejects empty, spaced, @, and overlong names", () => {
    expect(agentNameProblem("   ", [])).toBe("empty");
    expect(agentNameProblem("two words", [])).toBe("characters");
    expect(agentNameProblem("@me", [])).toBe("characters");
    expect(agentNameProblem("a".repeat(33), [])).toBe("tooLong");
    expect(agentNameProblem("a".repeat(32), [])).toBeNull();
  });

  it("rejects a taken name or a model line in any case", () => {
    expect(agentNameProblem("claude", ["Claude"])).toBe("taken");
    expect(agentNameProblem("SOL", [])).toBe("taken");
    expect(agentNameProblem("Fable", [])).toBe("taken");
  });
});

describe("agentModelLine", () => {
  it("reads the line only from a built-in line agent of its family", () => {
    expect(agentModelLine(agent("Opus", "line"))).toBe("opus");
    expect(agentModelLine(agent("Opus", "line", "codex"))).toBeNull();
    expect(agentModelLine(agent("Reviewer", "custom"))).toBeNull();
    expect(agentModelLine(agent("Opus 5.5", "model"))).toBeNull();
  });

  it("reads the line of an agent whose name carries its provider, or a name its company has yet to use", () => {
    expect(agentModelLine(agent("Krypton Google", "line", "google"))).toBe("krypton");
    expect(agentModelLine(agent("Grok", "line", "grok"))).toBe("grok");
  });
});

describe("agentFollowedLine", () => {
  const running = (kind: ChatAiAgentRead["agentKind"], name: string, modelId: string | null) => ({
    ...agent(name, kind),
    latestPolicy: modelId === null ? null : { modelId },
  });

  it("reads the line of a built-in line agent and the one a person's agent stores", () => {
    expect(agentFollowedLine(running("line", "Opus", null))).toBe("opus");
    expect(agentFollowedLine(running("custom", "Reviewer", "sonnet"))).toBe("sonnet");
  });

  it("reads none for an agent of one model", () => {
    expect(agentFollowedLine(running("custom", "Reviewer", "claude-opus-5-5"))).toBeNull();
    expect(agentFollowedLine(running("model", "Opus 5.5", "claude-opus-5-5"))).toBeNull();
    expect(agentFollowedLine(running("custom", "Reviewer", null))).toBeNull();
  });
});
