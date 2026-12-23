import { describe, expect, it, vi } from "vitest";
import {
  DEFAULT_SERVER_INSTALL_KIND,
  SERVER_ARCHITECTURES,
  SERVER_INSTALL_KINDS,
  SERVER_VERSION_PLACEHOLDER,
  serverUpdateSteps,
  type ServerUpdateTarget,
} from "./server-update";

// Load test-only Node APIs without introducing Node globals into the browser type environment.
const { readFileSync } = await vi.importActual<{
  readFileSync: (path: string, encoding: "utf8") => string;
}>("node:fs");
const { fileURLToPath, URL: NodeUrl } = await vi.importActual<{
  URL: typeof URL;
  fileURLToPath: (url: string) => string;
}>("node:url");

/** The server guide with shell line continuations joined and spaces collapsed, so a command reads as one line. */
const serverGuide = readFileSync(
  fileURLToPath(new NodeUrl("../../../../../docs/platforms/server/README.md", import.meta.url).href),
  "utf8",
)
  .replace(/\\\n/g, " ")
  .replace(/\s+/g, " ");

const anchor: ServerUpdateTarget = { role: "anchor", version: "1.4.0", architecture: "x86_64", delivers: false };

function commands(steps: ReturnType<typeof serverUpdateSteps>): string[] {
  return steps.flatMap((step) => (step.command === null ? [] : [step.command]));
}

describe("serverUpdateSteps", () => {
  it("updates a Podman server at once and leaves the rest to its daily check", () => {
    expect(serverUpdateSteps("podman", anchor)).toEqual([
      { id: "podmanUpdate", command: "podman auto-update" },
      { id: "checkVersion", command: null },
    ]);
  });

  it("replaces a Docker container with one that starts the server's own role", () => {
    const steps = serverUpdateSteps("docker", { ...anchor, role: "relay" });
    expect(steps.map((step) => step.id)).toEqual(["dockerPull", "dockerRemove", "dockerRun", "checkVersion"]);
    expect(steps[2].command).toMatch(/ghcr\.io\/opengrimoire\/ganbaru-server:latest relay$/);
    expect(serverUpdateSteps("docker", anchor)[2].command).toMatch(/:latest anchor$/);
  });

  it("keeps the delivery port of a server that delivers to other people", () => {
    expect(serverUpdateSteps("docker", { ...anchor, delivers: true })[2].command).toContain("-p 43823:43823 -p 43824:43824 ");
    expect(serverUpdateSteps("docker", anchor)[2].command).not.toContain("43824");
  });

  it("downloads the binary of the target release for the chosen processor", () => {
    const steps = serverUpdateSteps("binary", { ...anchor, architecture: "aarch64" });
    expect(steps.map((step) => step.id)).toEqual(["binaryDownload", "binaryInstall", "binaryRestart", "checkVersion"]);
    expect(steps[0].command).toContain("releases/download/app-v1.4.0 &&");
    expect(steps[0].command).toContain("ganbaru-server_1.4.0_linux_aarch64");
    expect(steps[1].command).toBe("sudo install -m 755 ganbaru-server_1.4.0_linux_aarch64 /usr/local/bin/ganbaru-server");
  });

  it("keeps the guide's placeholder when the version is unknown or could change the command", () => {
    for (const version of [null, "", "1.0.0; rm -rf ~", "../1.0.0", "1.0.0 2"]) {
      const [download] = serverUpdateSteps("binary", { ...anchor, version });
      expect(download.command).toContain(`app-v${SERVER_VERSION_PLACEHOLDER} &&`);
      expect(download.command).not.toContain("rm -rf");
    }
  });

  it("starts on the kind the server guide recommends", () => {
    expect(DEFAULT_SERVER_INSTALL_KIND).toBe("podman");
    expect(SERVER_INSTALL_KINDS[0]).toBe(DEFAULT_SERVER_INSTALL_KIND);
  });

  it("runs only commands the server guide documents", () => {
    for (const delivers of [false, true]) {
      for (const kind of SERVER_INSTALL_KINDS) {
        for (const command of commands(serverUpdateSteps(kind, { ...anchor, version: null, delivers }))) {
          for (const part of command.split(" && ")) {
            expect(serverGuide, `${kind}: ${part}`).toContain(part);
          }
        }
      }
    }
    expect(serverGuide).toContain("(use `linux_aarch64` on 64-bit ARM)");
    expect(SERVER_ARCHITECTURES).toEqual(["x86_64", "aarch64"]);
  });
});
