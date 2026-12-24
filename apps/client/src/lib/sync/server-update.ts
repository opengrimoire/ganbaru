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
export interface ServerInstallTarget {
  role: ServerRole;
  /** The release to install, or null when no version is known, which leaves the guide's placeholder. */
  version: string | null;
  architecture: ServerArchitecture;
}

/** What the update commands need to know about a server that runs already. */
export interface ServerUpdateTarget extends ServerInstallTarget {
  /** Whether a server with a full copy also delivers to other people, whose port its container must publish. */
  delivers: boolean;
}

/** The placeholder the server guide writes in place of a release version. */
export const SERVER_VERSION_PLACEHOLDER = "<version>";

/** The published container image, on its newest release. */
export const SERVER_IMAGE = "ghcr.io/opengrimoire/ganbaru-server:latest";
/** The port a server listens on unless it is configured otherwise. */
export const SERVER_PORT = 43823;
/** The port a server with a full copy delivers to other people on. */
export const SERVER_DELIVERY_PORT = 43824;
const RELEASE_DOWNLOADS = "https://github.com/opengrimoire/ganbaru/releases/download/app-v";
/** The name of the server's container, service, and system user. */
export const SERVER_SERVICE = "ganbaru-server";

/** Whether `version` is safe to place in a shell command and a download address. */
function plainVersion(version: string | null): string {
  const trimmed = version?.trim() ?? "";
  return /^[0-9A-Za-z][0-9A-Za-z.+-]*$/.test(trimmed) ? trimmed : SERVER_VERSION_PLACEHOLDER;
}

/** The commands that download and check a release binary and put it in place. */
export function serverBinaryCommands(
  target: Pick<ServerInstallTarget, "version" | "architecture">,
): { download: string; install: string } {
  const version = plainVersion(target.version);
  const file = `ganbaru-server_${version}_linux_${target.architecture}`;
  return {
    download: `base=${RELEASE_DOWNLOADS}${version} && curl -LO "$base/${file}" -LO "$base/SHA256SUMS" && sha256sum --check --ignore-missing SHA256SUMS`,
    install: `sudo install -m 755 ${file} /usr/local/bin/ganbaru-server`,
  };
}

/**
 * The command that lets devices reach `port` through whichever firewall tool the server has, and does nothing without
 * one, so nobody has to know whether there is a firewall. It looks for the tools as root, because some systems hide
 * them from other users.
 */
export function serverOpenPortCommand(port: number): string {
  const ufw = `if command -v ufw >/dev/null; then ufw allow ${port}/tcp; fi`;
  const firewalld = `if command -v firewall-cmd >/dev/null; then firewall-cmd --permanent --add-port=${port}/tcp && firewall-cmd --reload; fi`;
  return `sudo sh -c '${ufw}; ${firewalld}'`;
}

/** The command that stops and removes the server's Docker container, which keeps its data folder. */
export const SERVER_DOCKER_REMOVE_COMMAND = `sudo docker stop ${SERVER_SERVICE} && sudo docker rm ${SERVER_SERVICE}`;

/** The command that starts the server as a Docker container with its data folder, and with the delivery port if it `delivers`. */
export function serverDockerRunCommand(role: ServerRole, delivers: boolean): string {
  const ports = delivers ? [SERVER_PORT, SERVER_DELIVERY_PORT] : [SERVER_PORT];
  const published = ports.map((port) => `-p ${port}:${port}`).join(" ");
  return `sudo docker run -d --name ${SERVER_SERVICE} --restart unless-stopped ${published} -v /srv/ganbaru-server:/data ${SERVER_IMAGE} ${role}`;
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
        { id: "dockerPull", command: `sudo docker pull ${SERVER_IMAGE}` },
        { id: "dockerRemove", command: SERVER_DOCKER_REMOVE_COMMAND },
        { id: "dockerRun", command: serverDockerRunCommand(target.role, target.delivers) },
        { id: "checkVersion", command: null },
      ];
    case "binary": {
      const binary = serverBinaryCommands(target);
      return [
        { id: "binaryDownload", command: binary.download },
        { id: "binaryInstall", command: binary.install },
        { id: "binaryRestart", command: `sudo systemctl restart ${SERVER_SERVICE}` },
        { id: "checkVersion", command: null },
      ];
    }
  }
}
