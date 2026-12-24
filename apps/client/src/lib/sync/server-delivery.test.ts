import { describe, expect, it, vi } from "vitest";
import { isLocalServerAddress, serverDeliveryPort } from "./server-delivery";
import { SERVER_INSTALL_KINDS } from "./server-update";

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

describe("serverDeliveryPort", () => {
  it("publishes the port of a container and leaves a binary to its firewall", () => {
    expect(serverDeliveryPort("podman").publish).toContain("PublishPort=43824:43824");
    expect(serverDeliveryPort("docker").publish).toContain("-p 43823:43823 -p 43824:43824 ");
    expect(serverDeliveryPort("docker").firewall).toBeNull();
    expect(serverDeliveryPort("binary")).toEqual({ publish: null, firewall: expect.stringContaining("ufw allow 43824/tcp") });
  });

  it("starts the Docker container again as a full copy", () => {
    expect(serverDeliveryPort("docker").publish).toMatch(/ganbaru-server:latest anchor$/);
  });

  it("runs only commands the server guide documents", () => {
    for (const kind of SERVER_INSTALL_KINDS) {
      const { publish, firewall } = serverDeliveryPort(kind);
      for (const part of [publish, firewall].flatMap((command) => command?.split(" &&\n") ?? [])) {
        expect(serverGuide, `${kind}: ${part}`).toContain(part);
      }
    }
  });
});

describe("isLocalServerAddress", () => {
  it.each([
    "192.168.1.20", "10.0.0.4:43824", "172.16.3.4", "172.31.0.1", "100.101.4.5", "169.254.1.1", "127.0.0.1",
    "nas", "NAS.local", "nas.lan:43824", "box.home.arpa.", "fd12:3456::1", "[fe80::1]:43824", "::1",
  ])("knows that %s stays inside one network", (address) => {
    expect(isLocalServerAddress(address)).toBe(true);
  });

  it.each([
    "", "203.0.113.5", "172.32.0.1", "172.15.0.1", "100.63.0.1", "100.128.0.1", "example.com", "home.example.com:7443",
    "2001:db8::1", "[2001:db8::1]:43824", "local.example",
  ])("does not limit %s to one network", (address) => {
    expect(isLocalServerAddress(address)).toBe(false);
  });
});
