/**
 * The steps that update a self-hosted Ganbaru server, by how it was installed. The commands follow the Updates section
 * of `docs/platforms/server/README.md`, which stays their source of truth; a test checks every command against it.
 */

/** How a server was installed, as the server guide sets it up. */
export type ServerInstallKind = "podman" | "docker" | "binary";

/** The install kinds in the order the server guide lists them. */
export const SERVER_INSTALL_KINDS: readonly ServerInstallKind[] = ["podman", "docker", "binary"];

/**
 * The kind shown first while the server does not say how it was installed: Podman, which the server guide
 * recommends and sets up first.
 */
export const DEFAULT_SERVER_INSTALL_KIND: ServerInstallKind = "podman";

/** The role a server runs, which is also the command its container or service starts. */
export type ServerRole = "anchor" | "relay";

/** The processor a release binary is built for, named as in its file name. */
export type ServerArchitecture = "x86_64" | "aarch64";

/** The architectures in the order the server guide names them. */
export const SERVER_ARCHITECTURES: readonly ServerArchitecture[] = ["x86_64", "aarch64"];

/** What one step asks for, which names its localized sentence. */
export type ServerUpdateStepId =
  | "podmanUpdate"
  | "dockerPull"
  | "dockerRemove"
  | "dockerRun"
  | "binaryDownload"
  | "binaryInstall"
  | "binaryRestart"
  | "checkVersion";

/** One step of a server update, with the command to run when it has one. */
export interface ServerUpdateStep {
  id: ServerUpdateStepId;
  command: string | null;
}

/** What the commands need to know about the server and the release it should run. */
export interface ServerUpdateTarget {
  role: ServerRole;
  /** The release to install, or null when no version is known, which leaves the guide's placeholder. */
  version: string | null;
  architecture: ServerArchitecture;
}

/** The placeholder the server guide writes in place of a release version. */
export const SERVER_VERSION_PLACEHOLDER = "<version>";

const IMAGE = "ghcr.io/opengrimoire/ganbaru-server:latest";
const RELEASE_DOWNLOADS = "https://github.com/opengrimoire/ganbaru/releases/download/app-v";
const SERVICE = "ganbaru-server";

/** Whether `version` is safe to place in a shell command and a download address. */
function plainVersion(version: string | null): string {
  const trimmed = version?.trim() ?? "";
  return /^[0-9A-Za-z][0-9A-Za-z.+-]*$/.test(trimmed) ? trimmed : SERVER_VERSION_PLACEHOLDER;
}

/**
 * Lists the steps that update a server installed as `kind`, each with its command when it has one.
 *
 * @param kind How the server was installed.
 * @param target The server's role, the release to install, and the processor the binary is built for.
 */
export function serverUpdateSteps(kind: ServerInstallKind, target: ServerUpdateTarget): ServerUpdateStep[] {
  switch (kind) {
    case "podman":
      return [
        { id: "podmanUpdate", command: "podman auto-update" },
        { id: "checkVersion", command: null },
      ];
    case "docker":
      return [
        { id: "dockerPull", command: `sudo docker pull ${IMAGE}` },
        { id: "dockerRemove", command: `sudo docker stop ${SERVICE} && sudo docker rm ${SERVICE}` },
        {
          id: "dockerRun",
          command: `sudo docker run -d --name ${SERVICE} --restart unless-stopped -p 43823:43823 -v /srv/ganbaru-server:/data ${IMAGE} ${target.role}`,
        },
        { id: "checkVersion", command: null },
      ];
    case "binary": {
      const version = plainVersion(target.version);
      const file = `ganbaru-server_${version}_linux_${target.architecture}`;
      return [
        {
          id: "binaryDownload",
          command: `base=${RELEASE_DOWNLOADS}${version} && curl -LO "$base/${file}" -LO "$base/SHA256SUMS" && sha256sum --check --ignore-missing SHA256SUMS`,
        },
        { id: "binaryInstall", command: `sudo install -m 755 ${file} /usr/local/bin/ganbaru-server` },
        { id: "binaryRestart", command: `sudo systemctl restart ${SERVICE}` },
        { id: "checkVersion", command: null },
      ];
    }
  }
}
