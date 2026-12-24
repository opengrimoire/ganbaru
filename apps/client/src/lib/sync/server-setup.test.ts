import { describe, expect, it, vi } from "vitest";
import { SERVER_ADDRESS_COMMANDS, SERVER_ADDRESS_PLACEHOLDER, serverInstallSteps, serverSetupCodeCommand, serverSetupEndpoint } from "./server-setup";
import { SERVER_INSTALL_KINDS, type ServerInstallKind, type ServerInstallTarget } from "./server-update";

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

const documented: ServerInstallTarget = { role: "anchor", version: null, architecture: "x86_64" };

/** Every command that sets up a server installed as `kind`, from installing it to printing its setup code. */
function setupCommands(kind: ServerInstallKind, target: ServerInstallTarget): string[] {
  return [
    ...serverInstallSteps(kind, target).map((step) => step.command),
    ...Object.values(SERVER_ADDRESS_COMMANDS).filter((command) => command !== null),
    serverSetupCodeCommand(kind, target.role, ""),
  ];
}

describe("server setup commands", () => {
  it("runs only commands the server guide documents", () => {
    for (const kind of SERVER_INSTALL_KINDS) {
      for (const command of setupCommands(kind, documented)) {
        for (const part of collapse(command).split(" && ")) {
          expect(serverGuide, `${kind}: ${part}`).toContain(part);
        }
      }
    }
  });

  it("prints the setup code for the chosen role and address on every kind of install", () => {
    for (const kind of SERVER_INSTALL_KINDS) {
      expect(serverSetupCodeCommand(kind, "relay", "home.example.org"))
        .toMatch(/ganbaru-server relay setup --endpoint home\.example\.org:43823$/);
    }
  });

  it("starts the chosen role from every kind of install", () => {
    for (const kind of SERVER_INSTALL_KINDS) {
      const text = setupCommands(kind, { ...documented, role: "relay" }).join("\n");
      expect(text).not.toMatch(/\banchor\b/);
      expect(text).toMatch(/Exec=relay|:latest relay|ganbaru-server relay\n/);
    }
  });

  it("writes files whose closing marker stands alone on its line", () => {
    const heredocs = [serverInstallSteps("podman", documented)[0], serverInstallSteps("binary", documented)[2]];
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
