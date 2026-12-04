import { describe, expect, it } from "vitest";
import { isAgentParticipantId } from "./agent-participant-id";

const HEX = "0123456789abcdef0123456789abcdef";
const OWNER = "AbCd_-0123456789AbCd_-0123456789";

describe("isAgentParticipantId", () => {
  it("accepts every kind of agent id", () => {
    for (const id of [`agent:${HEX}`, `agent-model:${HEX}`, `agent-catalog:${HEX}`, `agent-of:${OWNER}:${HEX}`]) {
      expect(isAgentParticipantId(id), id).toBe(true);
    }
  });

  it("refuses people, malformed digits, and other values", () => {
    for (const id of [
      `person:${OWNER}`,
      `agent:${HEX.toUpperCase()}`,
      `agent:${HEX}0`,
      `agent-other:${HEX}`,
      `agent-of:${OWNER}${HEX}`,
      `agent-of:${OWNER.slice(1)}:${HEX}`,
      `agent-of:${OWNER}:${HEX.slice(1)}`,
      "",
      42,
      null,
    ]) {
      expect(isAgentParticipantId(id), String(id)).toBe(false);
    }
  });
});
