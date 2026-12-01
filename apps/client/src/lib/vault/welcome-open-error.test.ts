import { describe, expect, it } from "vitest";
import type { Translate } from "$lib/i18n/translator.svelte";
import { formatWelcomeOpenError } from "./welcome-open-error";

const t = ((key: string) => key) as Translate;

describe("formatWelcomeOpenError", () => {
  it("names unreadable linking data when it blocks a nested step", () => {
    const message =
      "create person identity: vault linking is disabled because its saved state could not be loaded: pairing state schema version is unsupported";
    expect(formatWelcomeOpenError(message, t)).toBe("vaultSetup.openFailedLinking");
    expect(formatWelcomeOpenError(new Error(message), t)).toBe("vaultSetup.openFailedLinking");
  });

  it("falls back to a general message for any other failure", () => {
    expect(formatWelcomeOpenError("database is locked", t)).toBe("vaultSetup.openFailed");
    expect(formatWelcomeOpenError(undefined, t)).toBe("vaultSetup.openFailed");
  });
});
