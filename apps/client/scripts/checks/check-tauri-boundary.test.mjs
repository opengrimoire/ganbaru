import { describe, expect, it } from "vitest";
import { desktopGraphViolations, desktopManifestViolations, tauriBoundaryViolations } from "./check-tauri-boundary.mjs";

/**
 * Builds cargo metadata from `[package, dependency, kind]` edges.
 *
 * @param {string[]} members Workspace crate names.
 * @param {[string, string, (string | null)?][]} edges Dependency edges; `kind` is null for a normal dependency.
 * @returns {import("./check-tauri-boundary.mjs").CargoMetadata} Metadata with names as identifiers.
 */
function metadata(members, edges) {
  const names = [...new Set([...members, ...edges.flatMap(([from, to]) => [from, to])])];
  return {
    packages: names.map((name) => ({ id: name, name })),
    workspace_members: members,
    resolve: {
      nodes: names.map((name) => ({
        id: name,
        deps: edges
          .filter(([from]) => from === name)
          .map(([, to, kind = null]) => ({ pkg: to, dep_kinds: [{ kind }] })),
      })),
    },
  };
}

describe("Tauri boundary check", () => {
  it("accepts Tauri in the shell crates and in packages no service reaches", () => {
    const graph = metadata(
      ["ganbaru", "ganbaru-tauri-app", "ganbaru-mobile-sync", "ganbaru-notes"],
      [
        ["ganbaru", "tauri"],
        ["ganbaru-tauri-app", "tauri-plugin-dialog"],
        ["ganbaru-tauri-app", "ganbaru-notes"],
        ["ganbaru-mobile-sync", "tauri"],
        ["tauri", "wry"],
        ["ganbaru-notes", "serde"],
      ],
    );
    expect(tauriBoundaryViolations(graph)).toEqual([]);
  });

  it("names the crate and the path to a direct or indirect dependency", () => {
    const graph = metadata(
      ["ganbaru-notes", "ganbaru-chat", "ganbaru-host"],
      [
        ["ganbaru-notes", "webkit2gtk"],
        ["ganbaru-chat", "tray-helper"],
        ["tray-helper", "gtk"],
        ["ganbaru-host", "ganbaru-chat"],
      ],
    );
    expect(tauriBoundaryViolations(graph)).toEqual([
      "ganbaru-notes -> webkit2gtk",
      "ganbaru-chat -> tray-helper -> gtk",
      "ganbaru-host -> ganbaru-chat -> tray-helper -> gtk",
    ]);
  });

  it("stops at Tauri instead of repeating the libraries below it", () => {
    const graph = metadata(
      ["ganbaru-chat"],
      [
        ["ganbaru-chat", "tauri"],
        ["tauri", "wry"],
        ["tauri", "tao"],
      ],
    );
    expect(tauriBoundaryViolations(graph)).toEqual(["ganbaru-chat -> tauri"]);
  });

  it("rejects build and own development dependencies but ignores those of other packages", () => {
    const graph = metadata(
      ["ganbaru-build", "ganbaru-dev", "ganbaru-clean"],
      [
        ["ganbaru-build", "tauri", "build"],
        ["ganbaru-dev", "tauri", "dev"],
        ["ganbaru-clean", "ganbaru-dev"],
      ],
    );
    expect(tauriBoundaryViolations(graph)).toEqual(["ganbaru-build -> tauri", "ganbaru-dev -> tauri"]);
  });
});

describe("desktop workspace boundary check", () => {
  it("accepts GPUI in the app package and services in every crate", () => {
    const graph = metadata(
      ["ganbaru-desktop", "ganbaru-notes-editor"],
      [
        ["ganbaru-desktop", "gpui-kit"],
        ["ganbaru-desktop", "ganbaru-notes-editor"],
        ["gpui-kit", "gpui"],
        ["ganbaru-notes-editor", "ganbaru-notes"],
      ],
    );
    expect(desktopGraphViolations(graph, ["ganbaru-desktop"])).toEqual([]);
  });

  it("rejects GPUI below a logic crate, and window libraries and shell crates everywhere", () => {
    const graph = metadata(
      ["ganbaru-desktop", "ganbaru-notes-editor"],
      [
        ["ganbaru-desktop", "preview"],
        ["preview", "wry"],
        ["ganbaru-desktop", "ganbaru-tauri-app"],
        ["ganbaru-notes-editor", "shapes"],
        ["shapes", "gpui_util"],
      ],
    );
    expect(desktopGraphViolations(graph, ["ganbaru-desktop"])).toEqual([
      "ganbaru-desktop -> preview -> wry",
      "ganbaru-desktop -> ganbaru-tauri-app",
      "ganbaru-notes-editor -> shapes -> gpui_util",
    ]);
  });

  it("reads the same rules from manifests, with renamed, target, and table dependencies", () => {
    const manifest = (path, text) => ({ path, text });
    expect(
      desktopManifestViolations([
        manifest("apps/desktop/app/Cargo.toml", '[features]\ngpui = []\n\n[dependencies]\ngpui-kit = { workspace = true }\nserde.workspace = true\n'),
        manifest("apps/desktop/crates/a/Cargo.toml", '[package]\nname = "gpui-free"\n\n[dependencies]\nserde = "1"\n'),
      ]),
    ).toEqual([]);
    expect(
      desktopManifestViolations([
        manifest("apps/desktop/Cargo.toml", '[workspace.dependencies]\nganbaru-tauri-app = { path = "x" }\n'),
        manifest("apps/desktop/app/Cargo.toml", "[target.'cfg(unix)'.dependencies]\ngtk = \"0.18\"\n"),
        manifest("apps/desktop/crates/a/Cargo.toml", '[dev-dependencies]\ndraw = { package = "gpui", version = "0.3" }\n'),
        manifest("apps/desktop/crates/b/Cargo.toml", '[dependencies.gpui-kit]\nworkspace = true\n'),
      ]),
    ).toEqual([
      "apps/desktop/Cargo.toml names the Tauri shell package ganbaru-tauri-app",
      "apps/desktop/app/Cargo.toml names the Tauri shell package gtk",
      "apps/desktop/crates/a/Cargo.toml names gpui, but only the app package may draw",
      "apps/desktop/crates/b/Cargo.toml names gpui-kit, but only the app package may draw",
    ]);
  });
});
