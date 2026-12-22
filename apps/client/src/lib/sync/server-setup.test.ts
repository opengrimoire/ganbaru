import { describe, expect, it, vi } from "vitest";
import { SERVER_ADDRESS_PLACEHOLDER, serverSetupEndpoint, serverSetupSteps, type ServerSetupTarget } from "./server-setup";
import { SERVER_INSTALL_KINDS } from "./server-update";

// Load test-only Node APIs without introducing Node globals into the browser type environment.
const { readFileSync } = await vi.importActual<{
  readFileSync: (path: string, encoding: "utf8") => string;
}>("node:fs");
const { fileURLToPath, URL: NodeUrl } = await vi.importActual<{
  URL: typeof URL;
  fileURLToPath: (url: string) => string;
}>("node:url");

/** Joins shell line continuations and collapses spaces, so a command compares by its words. */
function collapse(text: string): string {
  return text.replace(/\\\n/g, " ").replace(/\s+/g, " ").trim();
}

const serverGuide = collapse(
  readFileSync(fileURLToPath(new NodeUrl("../../../../../docs/platforms/server/README.md", import.meta.url).href), "utf8"),
);

const documented: ServerSetupTarget = { role: "anchor", version: null, architecture: "x86_64", address: "" };

describe("serverSetupSteps", () => {
  it("runs only commands the server guide documents", () => {
    for (const kind of SERVER_INSTALL_KINDS) {
      for (const step of serverSetupSteps(kind, documented)) {
        for (const part of collapse(step.command).split(" && ")) {
          expect(serverGuide, `${kind}: ${part}`).toContain(part);
        }
      }
    }
  });

  it("ends every kind with the command that prints the setup code for the chosen role and address", () => {
    for (const kind of SERVER_INSTALL_KINDS) {
      const last = serverSetupSteps(kind, { ...documented, role: "relay", address: "home.example.org" }).at(-1);
      expect(last?.id).toBe("setupCode");
      expect(last?.command).toMatch(/ganbaru-server relay setup --endpoint home\.example\.org:43823$/);
    }
  });

  it("starts the chosen role from every kind of install", () => {
    for (const kind of SERVER_INSTALL_KINDS) {
      const text = serverSetupSteps(kind, { ...documented, role: "relay" }).map((step) => step.command).join("\n");
      expect(text).not.toMatch(/\banchor\b/);
      expect(text).toMatch(/Exec=relay|:latest relay|ganbaru-server relay\n/);
    }
  });

  it("writes files whose closing marker stands alone on its line", () => {
    const heredocs = [serverSetupSteps("podman", documented)[0], serverSetupSteps("binary", documented)[2]];
    for (const step of heredocs) expect(step.command).toMatch(/<<'EOF'\n\[[\s\S]+\nEOF$/);
  });
});

describe("serverSetupEndpoint", () => {
  it("adds the default port to an address without one", () => {
    expect(serverSetupEndpoint(" 192.168.1.20 ")).toBe("192.168.1.20:43823");
    expect(serverSetupEndpoint("nas.local")).toBe("nas.local:43823");
    expect(serverSetupEndpoint("fd00::1")).toBe("[fd00::1]:43823");
    expect(serverSetupEndpoint("[fd00::1]")).toBe("[fd00::1]:43823");
  });

  it("keeps a port the address already has", () => {
    expect(serverSetupEndpoint("example.org:5000")).toBe("example.org:5000");
    expect(serverSetupEndpoint("[fd00::1]:5000")).toBe("[fd00::1]:5000");
  });

  it("keeps the placeholder for an address that could change the command", () => {
    for (const address of ["", "a b", "$(reboot)", "nas; rm -rf ~", "-x", "https://nas.local"]) {
      expect(serverSetupEndpoint(address)).toBe(`${SERVER_ADDRESS_PLACEHOLDER}:43823`);
    }
  });
});
