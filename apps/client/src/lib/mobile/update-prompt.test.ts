import { describe, expect, it } from "vitest";
import { mobileUpdatePromptContent, type MobileUpdatePromptContext } from "./update-prompt";

const offered: MobileUpdatePromptContext = {
  promptVersion: "0.2.0",
  installPhase: "idle",
  offerFits: true,
  installShownElsewhere: false,
};

describe("mobileUpdatePromptContent", () => {
  it("offers a version only where the offer covers nothing", () => {
    expect(mobileUpdatePromptContent(offered)).toBe("offer");
    expect(mobileUpdatePromptContent({ ...offered, offerFits: false })).toBeNull();
    expect(mobileUpdatePromptContent({ ...offered, promptVersion: null })).toBeNull();
  });

  it("shows a running or failed install over pages and for a version whose offer was closed", () => {
    for (const installPhase of ["preparing", "permission", "downloading", "verifying", "installing", "failed"] as const) {
      expect(mobileUpdatePromptContent({ ...offered, installPhase, offerFits: false, promptVersion: null })).toBe("install");
    }
  });

  it("leaves the install to a view that already shows it", () => {
    expect(mobileUpdatePromptContent({ ...offered, installPhase: "failed", installShownElsewhere: true })).toBeNull();
  });
});
